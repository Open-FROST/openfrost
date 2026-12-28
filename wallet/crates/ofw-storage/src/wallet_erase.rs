//! Resumable desktop wallet erase that follows design 24's erase-pending record rule.

#![forbid(unsafe_code)]

use std::fmt;
use std::path::Path;

use ofw_keyslot::{Keyring, Platform, StartError};

use crate::erase_owner::{prove_ownership, OwnedItems};
use crate::erase_record::{
    find_erase_record, remove_erase_record, sync_found_record, write_erase_record,
};
use crate::fs_atomic::sync;
use crate::keychain::{
    delete_unlock_verified, pwslot_account, pwslot_prefix, KeychainBackend, KeychainDomain,
};
use crate::root::HardenedRoot;
use crate::unlock::{staging_account_for_dir, WalletProbe};
use crate::StorageError;

/// Erases the desktop wallet at `dir`, or finishes an erase that an earlier call began.
///
/// Erase first checks for an erase-pending record. It then reads `keyring` and syncs the descriptor
/// that supplied the bytes. If that sync fails, erase stops with nothing changed. A fresh erase
/// needs a parseable format 1 desktop `keyring`. It writes and syncs the record next. After any
/// later failure the wallet refuses everything but erase.
///
/// A resumed erase also accepts a missing or half-wiped `keyring`. It syncs the found record next,
/// and then the directory. A copied record or keyring may exist only in cache, so these syncs come
/// before any proof of ownership, keychain deletion or wipe. If one of them fails, erase stops with
/// nothing changed too.
///
/// When a live `pwslot` item opens the keyring, erase deletes every `pwslot` item of the store.
/// Other copies of the store then lose their keychain unlock, so the app shows
/// [`WalletProbe::erase_warning`] first. Erase then deletes the folder's own staging item, wipes
/// the allowlisted files and deletes the record, last. The store's `VersionFloor` item stays. The
/// directory stays too, because erase can't prove that the wallet made the directory.
pub fn erase_wallet(dir: &Path, keychain: &mut dyn KeychainBackend) -> Result<(), StorageError> {
    let mut root = HardenedRoot::open_existing(dir.to_path_buf())?;
    let staging = staging_account_for_dir(root.path())?;
    let found = find_erase_record(&root)?;
    let keyring = read_keyring_for_erase(&root, found.is_some())?;
    match found {
        Some(record) => sync_found_record(&root, &record)?,
        None => write_erase_record(&root)?,
    }
    let owned = match keyring {
        Some(keyring) => prove_ownership(&mut root, &keyring, keychain)?,
        None => None,
    };
    erase_entries(&mut root, &staging, owned.as_ref(), keychain)
}

/// Names what the app tells the user before an erase.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EraseWarning {
    /// Erase deletes the store's keychain unlock items. Every other copy of the wallet then opens
    /// only with a fallback password, and a copy without a fallback password no longer opens.
    OtherCopiesLoseKeychainUnlock,
}

impl fmt::Display for EraseWarning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::OtherCopiesLoseKeychainUnlock => {
                "other copies may lose keychain unlock and become inaccessible without a fallback password"
            }
        })
    }
}

impl WalletProbe {
    /// Show this warning before a fresh or resumed erase. A pending record might be a copy
    /// taken after promotion, so it warrants a warning even before ownership is known.
    pub fn erase_warning(&self) -> Option<EraseWarning> {
        match self {
            Self::ErasePending
            | Self::Locked {
                has_keychain_unlock: true,
                ..
            } => Some(EraseWarning::OtherCopiesLoseKeychainUnlock),
            _ => None,
        }
    }
}

/// Runs erase's steps after the record: it deletes the unlock items, wipes the allowlisted files
/// and deletes the record last.
pub(crate) fn erase_entries(
    root: &mut HardenedRoot,
    staging: &str,
    owned: Option<&OwnedItems>,
    keychain: &mut dyn KeychainBackend,
) -> Result<(), StorageError> {
    delete_unlock_items(staging, owned, keychain)?;
    root.erase_wallet_entries_only()?;
    remove_erase_record(root)
}

/// Reads and parses `keyring`, then syncs the descriptor that supplied the bytes. A fresh erase
/// requires a parseable keyring. A resumed erase may find it half-wiped or gone. A half-wiped
/// keyring needs the sync too, because a power loss could tear bytes that exist only in cache and
/// block every retry. Any other read or parse failure stops a resumed erase, because the keyring
/// may still open with a live item that erase must delete.
fn read_keyring_for_erase(
    root: &HardenedRoot,
    resuming: bool,
) -> Result<Option<Keyring>, StorageError> {
    let read = root.read_keyring_with_file();
    let Some((file, bytes)) = read.map_err(|e| StorageError::Io(e.op(), e.kind()))? else {
        return if resuming {
            Ok(None)
        } else {
            Err(StorageError::NotFound)
        };
    };
    let keyring = match Keyring::parse(&bytes, Platform::Desktop) {
        Ok(keyring) => Some(keyring),
        Err(_) if resuming && wipe_began(&bytes) => None,
        Err(err) => return Err(StorageError::KeyslotStart(StartError::Format(err))),
    };
    sync(&file).map_err(|e| StorageError::Io("sync_keyring", e.kind()))?;
    Ok(keyring)
}

/// A torn zero write can only replace some of the original magic bytes with zeros.
/// Any other change could be a different format with live unlock items.
fn wipe_began(bytes: &[u8]) -> bool {
    let magic = ofw_keyslot::KEYRING_MAGIC;
    bytes.get(..magic.len()).is_some_and(|head| {
        head.contains(&0)
            && head
                .iter()
                .zip(magic)
                .all(|(&seen, old)| seen == 0 || seen == old)
    })
}

/// Deletes the store's items when a live item proved ownership, then the folder's staging item.
fn delete_unlock_items(
    staging: &str,
    owned: Option<&OwnedItems>,
    keychain: &mut dyn KeychainBackend,
) -> Result<(), StorageError> {
    if !keychain.supports_floor() {
        return Ok(());
    }
    if let Some(owned) = owned {
        delete_store_items(owned, keychain)?;
    }
    delete_unlock_verified(keychain, staging).map_err(StorageError::Keychain)
}

/// Deletes the store's orphaned items, then its live items. The live items go last, because they
/// prove ownership for a retry.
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
    for acct in orphans.iter().chain(&live) {
        delete_unlock_verified(keychain, acct)?;
    }
    Ok(())
}
