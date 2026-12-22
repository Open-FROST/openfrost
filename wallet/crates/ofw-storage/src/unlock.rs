//! Unlock configuration types, nibble-push keychain password encoding and orphan sweeps.

#![forbid(unsafe_code)]

use std::fmt;
use std::fs;
use std::path::{Component, Path};

use ofw_codec::hex;
use ofw_keyslot::{
    ChangeError, Env, FactorKind, Keyring, NoKeystore, OpenError, Password, SlotConfigError,
    SlotId, StoreId,
};
use ofw_secret::Secret;
use sha2::{Digest, Sha256};

use crate::entropy::UNLOCK_SECRET_LEN;
use crate::floor::KeychainFloor;
use crate::keychain::{pwslot_prefix, KeychainBackend, KeychainDomain};
use crate::root::HardenedRoot;
use crate::states::WalletStates;
use crate::{KeychainError, StorageError};

/// Unauthenticated summary returned by [`crate::probe_wallet`] before unlock.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WalletProbe {
    /// The directory is absent or has no keyring, staged keyring or generation folder.
    Empty,
    /// Wallet fragments exist without a keyring or erase record. Restore the matching keyring.
    NeedsRecovery,
    /// An erase record is present, so the wallet refuses everything but [`crate::erase_wallet`].
    ErasePending,
    /// A format 1 desktop `keyring` exists and is ready to unlock.
    Locked {
        /// Store identifier from the keyring header.
        store_id: StoreId,
        /// Current keyring generation.
        generation: u64,
        /// Total number of slots in the keyring.
        slot_count: usize,
        /// Whether a password slot has its live keychain item.
        has_keychain_unlock: bool,
        /// Holds `Some(false)` when every password slot has its keychain item, and `None`
        /// otherwise. A slot without an item holds a user password or a keychain secret whose
        /// item is gone. Keychain secrets and user passwords are both password slots, so probe
        /// never reports `Some(true)` until the native keychain factor lands.
        has_fallback_password: Option<bool>,
    },
}

/// Initial unlock factor configuration for [`crate::create_wallet`].
pub enum CreateAuth<'a> {
    /// Enroll one random 32-byte unlock secret stored in the OS keychain.
    Keychain,
    /// Enroll one user-chosen password slot from two separate user entries.
    Password {
        /// First user password entry.
        typed: &'a Password,
        /// Confirmation user password entry.
        retyped: &'a Password,
    },
    /// Enroll a keychain slot plus a fallback user-chosen password slot wrapping one master key.
    KeychainWithPasswordFallback {
        /// First fallback password entry.
        typed: &'a Password,
        /// Confirmation fallback password entry.
        retyped: &'a Password,
    },
}

impl fmt::Debug for CreateAuth<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Keychain => f.write_str("CreateAuth::Keychain"),
            Self::Password { .. } => f.write_str("CreateAuth::Password(..)"),
            Self::KeychainWithPasswordFallback { .. } => {
                f.write_str("CreateAuth::KeychainWithPasswordFallback(..)")
            }
        }
    }
}

/// Fresh re-authentication credential for slot mutations on an open wallet.
pub enum Reauth<'a> {
    /// Re-authenticate using the store's keychain unlock secret.
    Keychain,
    /// Re-authenticate using a user-supplied password.
    Password(&'a Password),
}

impl fmt::Debug for Reauth<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Keychain => f.write_str("Reauth::Keychain"),
            Self::Password(_) => f.write_str("Reauth::Password(..)"),
        }
    }
}

fn hex_nibble(nibble: u8) -> u8 {
    match nibble {
        0..=9 => b'0' + nibble,
        _ => b'a' + (nibble - 10),
    }
}

/// Pushes a 32-byte secret directly into a 64-byte lowercase-hex [`Password`] with zero copies.
pub(crate) fn secret_32_to_password(secret: &Secret) -> Result<Password, StorageError> {
    if secret.len() != UNLOCK_SECRET_LEN {
        return Err(StorageError::InvalidInput);
    }
    let mut pwd = Password::new();
    for &byte in secret.as_bytes() {
        pwd.push(hex_nibble(byte >> 4))?;
        pwd.push(hex_nibble(byte & 0x0F))?;
    }
    pwd.validate()?;
    Ok(pwd)
}

/// Canonicalizes the longest existing ancestor of `dir` so staging keys agree before/after mkdir.
pub(crate) fn canonical_wallet_path_bytes(dir: &Path) -> Result<Vec<u8>, StorageError> {
    let mut tail = Vec::new();
    let mut cur = dir;
    loop {
        match fs::canonicalize(cur) {
            Ok(mut resolved) => {
                for part in tail.into_iter().rev() {
                    resolved.push(part);
                }
                return Ok(path_to_bytes(&resolved));
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => return Err(StorageError::Io("canonicalize", err.kind())),
        }
        let name = cur.file_name().ok_or(StorageError::InvalidInput)?;
        if matches!(
            Path::new(name).components().next(),
            Some(Component::ParentDir | Component::RootDir | Component::Prefix(_))
        ) {
            return Err(StorageError::InvalidInput);
        }
        tail.push(name.to_os_string());
        cur = cur
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
    }
}

fn path_to_bytes(path: &Path) -> Vec<u8> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        path.as_os_str().as_bytes().to_vec()
    }
    #[cfg(not(unix))]
    {
        path.to_string_lossy().as_bytes().to_vec()
    }
}

/// Names the staging item of `dir`: `staging.` and the SHA-256 of the canonical path, in hex.
pub(crate) fn staging_account_for_dir(dir: &Path) -> Result<String, StorageError> {
    let digest = Sha256::digest(canonical_wallet_path_bytes(dir)?);
    Ok(format!("staging.{}", hex::encode(&digest)))
}

pub(crate) fn map_open_err(err: OpenError) -> StorageError {
    match err {
        OpenError::FloorMissing => StorageError::MissingFloor,
        OpenError::BelowFloor => StorageError::BelowFloor,
        OpenError::WrapFailed => StorageError::WrongCredentials,
        OpenError::UnsupportedFactor(_) => StorageError::UnsupportedFactor,
        OpenError::Password(e) => StorageError::Password(e),
        OpenError::Locked => StorageError::Locked,
        other => StorageError::KeyslotOpen(other),
    }
}

/// Maps the result of a change, and clears the umask notes of `root` and `states`. A change that
/// never committed because the umask cleared an owner bit of its new entry returns
/// `RestrictiveUmask`.
pub(crate) fn map_change_result<T>(
    result: Result<T, ChangeError>,
    root: &mut HardenedRoot,
    states: &mut WalletStates,
) -> Result<T, StorageError> {
    let umask = root.take_umask_refused() | states.take_umask_refused();
    result.map_err(|err| change_error(err, umask))
}

/// Maps a failed change whose new entry the umask may have refused. The refusal names the cause
/// only of a change that never committed. An owner guard's error and every later error are more
/// serious, so they keep their own mapping.
pub(crate) fn change_error(err: ChangeError, umask: bool) -> StorageError {
    match err {
        ChangeError::NotCommitted(_) if umask => StorageError::RestrictiveUmask,
        other => map_change_err(other),
    }
}

pub(crate) fn map_change_err(err: ChangeError) -> StorageError {
    match err {
        ChangeError::Locked => StorageError::Locked,
        ChangeError::StoreExists => StorageError::AlreadyExists,
        ChangeError::BelowFloor => StorageError::BelowFloor,
        ChangeError::InvalidSlot(SlotConfigError::Password(e)) => StorageError::Password(e),
        other => StorageError::KeyslotChange(other),
    }
}

/// Returns the single-factor password slots, the only slots this desktop build opens, in keyring
/// order. Keychain unlock secrets are password slots too.
pub(crate) fn password_slot_ids(keyring: &Keyring) -> Vec<SlotId> {
    keyring
        .slots()
        .iter()
        .filter(|s| s.entries.len() == 1 && s.entries[0].kind == FactorKind::Password)
        .map(|s| s.id)
        .collect()
}

/// Deletes orphaned `pwslot.<store_id>.*` items for removed slots and any leftover staging item.
///
/// It tries every deletion and returns the first keychain failure. The caller then keeps the
/// unlocked wallet and warns the user, as design 24's cleanup rule requires.
pub(crate) fn sweep_orphan_unlock_items(
    store_id: StoreId,
    live_slots: &[SlotId],
    staging_acct: &str,
    keychain: &mut dyn KeychainBackend,
) -> Option<KeychainError> {
    if !keychain.supports_floor() {
        return None;
    }
    let mut first = keychain
        .delete(KeychainDomain::UnlockSecret, staging_acct)
        .err();
    let accounts = match keychain.list_accounts(KeychainDomain::UnlockSecret) {
        Ok(accounts) => accounts,
        Err(err) => return first.or(Some(err)),
    };
    let prefix = pwslot_prefix(store_id);
    for acct in accounts {
        let Some(slot_hex) = acct.strip_prefix(&prefix) else {
            continue;
        };
        if !live_slots.iter().any(|id| id.to_hex() == slot_hex) {
            let deleted = keychain.delete(KeychainDomain::UnlockSecret, &acct);
            first = first.or(deleted.err());
        }
    }
    first
}

/// Runs `f` with a desktop `ofw_keyslot::Env` wired to `root`, `states` and optional floor.
pub(crate) fn with_desktop_env<T>(
    root: &mut HardenedRoot,
    states: &mut WalletStates,
    kc: &mut dyn KeychainBackend,
    f: impl FnOnce(&mut Env<'_>) -> T,
) -> T {
    let mut ks = NoKeystore;
    if kc.supports_floor() {
        let mut floor = KeychainFloor::new(kc);
        let mut env = Env {
            root,
            keystore: &mut ks,
            states,
            floor: Some(&mut floor),
        };
        f(&mut env)
    } else {
        let mut env = Env {
            root,
            keystore: &mut ks,
            states,
            floor: None,
        };
        f(&mut env)
    }
}
