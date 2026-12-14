//! The keychain registry lists the folders that hold a copy of each store.
//!
//! Each registration is one item, `dirs.<store>.<folder hash>`, so registering and unregistering
//! a folder are single keychain calls that never race on a shared value. Erase deletes a store's
//! unlock items only when the registry lists no other folder for the store.

#![forbid(unsafe_code)]

use std::path::Path;

use ofw_codec::hex;
use ofw_keyslot::StoreId;
use sha2::{Digest, Sha256};

use crate::keychain::{KeychainBackend, KeychainDomain};
use crate::unlock::canonical_wallet_path_bytes;
use crate::{KeychainError, StorageError};

/// The value of every registration, which marks the item's format.
const REGISTRATION: &[u8] = &[1];

/// A folder's name in the keychain: the SHA-256 of the folder's canonical path, in lowercase hex.
pub(crate) struct Folder(String);

impl Folder {
    /// Hashes the canonical path of `dir`.
    pub(crate) fn of(dir: &Path) -> Result<Self, StorageError> {
        let digest = Sha256::digest(canonical_wallet_path_bytes(dir)?);
        Ok(Self(hex::encode(&digest)))
    }

    /// Formats the account of this folder's staging item.
    pub(crate) fn staging_account(&self) -> String {
        format!("staging.{}", self.0)
    }

    /// Formats the account that registers this folder for `store_id`.
    fn registration(&self, store_id: StoreId) -> String {
        format!("{}{}", prefix(store_id), self.0)
    }
}

/// Formats the prefix of every registration of `store_id`.
fn prefix(store_id: StoreId) -> String {
    format!("dirs.{}.", store_id.to_hex())
}

/// Registers `folder` for `store_id`, and returns a failure for the caller to report. The next
/// open registers the folder again.
pub(crate) fn register(
    kc: &mut dyn KeychainBackend,
    store_id: StoreId,
    folder: &Folder,
) -> Option<KeychainError> {
    if !kc.supports_floor() {
        return None;
    }
    let account = folder.registration(store_id);
    kc.set(KeychainDomain::Directories, &account, REGISTRATION)
        .err()
}

/// Reports whether the registry lists `folder` for `store_id`.
pub(crate) fn is_registered(
    kc: &dyn KeychainBackend,
    store_id: StoreId,
    folder: &Folder,
) -> Result<bool, KeychainError> {
    kc.contains(KeychainDomain::Directories, &folder.registration(store_id))
}

/// Reports whether the registry lists a folder other than `folder` for `store_id`.
pub(crate) fn lists_another(
    kc: &dyn KeychainBackend,
    store_id: StoreId,
    folder: &Folder,
) -> Result<bool, KeychainError> {
    let (prefix, own) = (prefix(store_id), folder.registration(store_id));
    let accounts = kc.list_accounts(KeychainDomain::Directories)?;
    Ok((accounts.iter()).any(|account| account.starts_with(&prefix) && *account != own))
}

/// Deletes the registration of `folder` for `store_id`.
pub(crate) fn unregister(
    kc: &mut dyn KeychainBackend,
    store_id: StoreId,
    folder: &Folder,
) -> Result<(), KeychainError> {
    kc.delete(KeychainDomain::Directories, &folder.registration(store_id))
}
