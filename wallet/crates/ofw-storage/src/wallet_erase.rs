//! Resumable desktop wallet erase that follows design 24's erase-pending record rule.

#![forbid(unsafe_code)]

use std::path::Path;

use ofw_keyslot::{
    CleanupError, Keyring, MissingFloor, OpenError, Platform, RekeyClock, Root, SlotId, StartError,
    StoreId,
};

use crate::erase_record::{erase_pending, remove_erase_record, write_erase_record};
use crate::keychain::{
    floor_account, pwslot_account, pwslot_prefix, KeychainBackend, KeychainDomain,
};
use crate::root::HardenedRoot;
use crate::states::WalletStates;
use crate::unlock::staging_account_for_dir;
use crate::unlock_ops::try_live_pwslots;
use crate::StorageError;

/// The store whose unlock items erase may delete, and the slots that its keyring still holds.
pub(crate) struct OwnedItems {
    pub(crate) store_id: StoreId,
    pub(crate) live_slots: Vec<SlotId>,
    /// Deletes the store's floor item too. Only a rollback sets this, because its store never
    /// reached a caller, so no older copy of the store needs the floor.
    pub(crate) with_floor: bool,
}

/// Erases the desktop wallet at `dir`, or finishes an erase that an earlier call began.
///
/// A fresh erase needs a parseable format 1 desktop `keyring`. It first writes and syncs the
/// erase-pending record, so that after any later failure the wallet refuses everything but erase.
/// It then deletes the directory's staging item, and every `pwslot.<store>.*` item of the store
/// only when one of them opened this keyring. Then it wipes the allowlisted files and deletes the
/// record, last. The store's `VersionFloor` item stays. The directory stays too, because erase
/// can't prove that the wallet made the directory.
pub fn erase_wallet(dir: &Path, keychain: &mut dyn KeychainBackend) -> Result<(), StorageError> {
    let mut root = HardenedRoot::open_existing(dir.to_path_buf())?;
    let resuming = erase_pending(&root)?;
    let keyring = read_keyring_for_erase(&mut root, resuming)?;
    if !resuming {
        write_erase_record(&root)?;
    }
    let owned = match keyring {
        Some(keyring) => authenticated_items(&mut root, &keyring, keychain)?,
        None => None,
    };
    erase_entries(&mut root, owned.as_ref(), keychain)
}

/// Runs erase's steps after the record: it deletes the unlock items, wipes the allowlisted files
/// and deletes the record last.
pub(crate) fn erase_entries(
    root: &mut HardenedRoot,
    owned: Option<&OwnedItems>,
    keychain: &mut dyn KeychainBackend,
) -> Result<(), StorageError> {
    delete_unlock_items(root.path(), owned, keychain)?;
    root.erase_wallet_entries_only()?;
    remove_erase_record(root)
}

/// Reads the keyring, which a fresh erase requires and a resumed erase may find wiped or gone.
/// Any other read or parse failure stops a resumed erase too, because the keyring may still open
/// with a live item that erase must delete.
fn read_keyring_for_erase(
    root: &mut HardenedRoot,
    resuming: bool,
) -> Result<Option<Keyring>, StorageError> {
    let read = root.read_keyring();
    let Some(bytes) = read.map_err(|e| StorageError::Io(e.op(), e.kind()))? else {
        return if resuming {
            Ok(None)
        } else {
            Err(StorageError::NotFound)
        };
    };
    match Keyring::parse(&bytes, Platform::Desktop) {
        Ok(keyring) => Ok(Some(keyring)),
        Err(_) if resuming && wipe_began(&bytes) => Ok(None),
        Err(err) => Err(StorageError::KeyslotStart(StartError::Format(err))),
    }
}

/// Reports whether erase's wipe reached the keyring. The wipe writes zeros from the first byte,
/// and every keyring starts with the nonzero magic `OFKR`.
fn wipe_began(bytes: &[u8]) -> bool {
    bytes.first() == Some(&0)
}

/// Returns the store that one of its live `pwslot` items opened at or above the version floor.
///
/// The keyring header isn't authenticated before a slot opens, so a forged keyring can name
/// another wallet's store. A missing floor counts as confirmed, because erase deletes the store.
/// Erase deletes only its staging item when an open disproves ownership. Any other failure stops
/// erase with its record kept, because the failure can pass.
fn authenticated_items(
    root: &mut HardenedRoot,
    keyring: &Keyring,
    keychain: &mut dyn KeychainBackend,
) -> Result<Option<OwnedItems>, StorageError> {
    if !keychain.supports_floor() {
        return Ok(None);
    }
    let (path, fd, dev_ino) = (root.path().to_path_buf(), root.dir_fd(), root.dev_ino());
    let mut states = WalletStates::new(path, fd, dev_ino, RekeyClock::at_rekey(0, 0));
    let mut saw_mismatch = false;
    let missing = MissingFloor::Accept;
    match try_live_pwslots(
        root,
        &mut states,
        keyring,
        keychain,
        missing,
        &mut saw_mismatch,
    ) {
        Ok(store) => Ok(store.map(|store| OwnedItems {
            store_id: store.store_id(),
            live_slots: store.slot_ids(),
            with_floor: false,
        })),
        Err(err) if disproves_ownership(&err) => Ok(None),
        Err(err) => Err(err),
    }
}

/// Reports whether an open failure shows that erase may not delete the store's items. A keyring
/// below the floor is an older copy, and the newer keyring owns the items. A keyring that fails
/// its own checks proves nothing.
fn disproves_ownership(err: &StorageError) -> bool {
    matches!(
        err,
        StorageError::BelowFloor
            | StorageError::UnsupportedFactor
            | StorageError::Password(_)
            | StorageError::KeyslotOpen(
                OpenError::SlotSet(_)
                    | OpenError::SlotNotFound
                    | OpenError::MissingPassword
                    | OpenError::Cleanup(CleanupError::BelowFloor)
            )
    )
}

/// Deletes the staging item, then the store's items. An interrupted erase thus keeps the item
/// that can authenticate the retry as long as possible.
fn delete_unlock_items(
    dir: &Path,
    owned: Option<&OwnedItems>,
    keychain: &mut dyn KeychainBackend,
) -> Result<(), StorageError> {
    if !keychain.supports_floor() {
        return Ok(());
    }
    keychain.delete(KeychainDomain::UnlockSecret, &staging_account_for_dir(dir)?)?;
    match owned {
        Some(owned) => delete_store_items(owned, keychain),
        None => Ok(()),
    }
}

/// Deletes the store's orphaned items, then its floor item if asked, then its live items last.
fn delete_store_items(
    owned: &OwnedItems,
    keychain: &mut dyn KeychainBackend,
) -> Result<(), StorageError> {
    let prefix = pwslot_prefix(owned.store_id);
    let live: Vec<String> = (owned.live_slots.iter())
        .map(|&slot| pwslot_account(owned.store_id, slot))
        .collect();
    let mut accounts = keychain.list_accounts(KeychainDomain::UnlockSecret)?;
    accounts.retain(|acct| acct.starts_with(&prefix));
    let (live, orphans): (Vec<_>, Vec<_>) = accounts.into_iter().partition(|a| live.contains(a));
    for acct in orphans {
        keychain.delete(KeychainDomain::UnlockSecret, &acct)?;
    }
    if owned.with_floor {
        keychain.delete(KeychainDomain::VersionFloor, &floor_account(owned.store_id))?;
    }
    for acct in live {
        keychain.delete(KeychainDomain::UnlockSecret, &acct)?;
    }
    Ok(())
}
