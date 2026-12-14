//! Resumable desktop wallet erase that follows design 24's erase-pending record rule.

#![forbid(unsafe_code)]

use std::path::Path;

use ofw_keyslot::{Keyring, Platform, Root, StartError};

use crate::dir_registry::{unregister, Folder};
use crate::erase_owner::{prove_ownership, OwnedItems};
use crate::erase_record::{erase_pending, remove_erase_record, write_erase_record};
use crate::keychain::KeychainDomain;
use crate::keychain::{floor_account, pwslot_account, pwslot_prefix, KeychainBackend};
use crate::root::HardenedRoot;
use crate::StorageError;

/// Erases the desktop wallet at `dir`, or finishes an erase that an earlier call began.
///
/// A fresh erase needs a parseable format 1 desktop `keyring`. It first writes and syncs the
/// erase-pending record, so that after any later failure the wallet refuses everything but erase.
/// With a proof of ownership on the store's last registered folder, it deletes the store's unlock
/// items. It then deletes the folder's staging item and registration, wipes the allowlisted files
/// and deletes the record, last. The store's `VersionFloor` item stays. The directory stays too,
/// because erase can't prove that the wallet made the directory.
pub fn erase_wallet(dir: &Path, keychain: &mut dyn KeychainBackend) -> Result<(), StorageError> {
    let mut root = HardenedRoot::open_existing(dir.to_path_buf())?;
    let folder = Folder::of(root.path())?;
    let resuming = erase_pending(&root)?;
    let keyring = read_keyring_for_erase(&mut root, resuming)?;
    if !resuming {
        write_erase_record(&root)?;
    }
    let owned = match keyring {
        Some(keyring) => prove_ownership(&mut root, &keyring, &folder, keychain)?,
        None => None,
    };
    erase_entries(&mut root, &folder, owned.as_ref(), keychain)
}

/// Runs erase's steps after the record: it deletes the unlock items, wipes the allowlisted files
/// and deletes the record last.
pub(crate) fn erase_entries(
    root: &mut HardenedRoot,
    folder: &Folder,
    owned: Option<&OwnedItems>,
    keychain: &mut dyn KeychainBackend,
) -> Result<(), StorageError> {
    delete_unlock_items(folder, owned, keychain)?;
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

/// Deletes the store's items on its last folder, then the folder's staging item, then the
/// folder's registration. Each step keeps a proof of ownership for a retry as long as possible.
fn delete_unlock_items(
    folder: &Folder,
    owned: Option<&OwnedItems>,
    keychain: &mut dyn KeychainBackend,
) -> Result<(), StorageError> {
    if !keychain.supports_floor() {
        return Ok(());
    }
    if let Some(owned) = owned.filter(|owned| !owned.shared) {
        delete_store_items(owned, keychain)?;
    }
    keychain.delete(KeychainDomain::UnlockSecret, &folder.staging_account())?;
    match owned {
        Some(owned) => Ok(unregister(keychain, owned.store_id, folder)?),
        None => Ok(()),
    }
}

/// Deletes the store's orphaned items, then its floor item if asked, then its live items, then the
/// staging items that open the keyring.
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
    for acct in live.iter().chain(&owned.staged) {
        keychain.delete(KeychainDomain::UnlockSecret, acct)?;
    }
    Ok(())
}
