//! Unlock configuration types, nibble-push keychain password encoding and orphan sweeps.

#![forbid(unsafe_code)]

use std::fmt;
use std::fs;
use std::path::{Component, Path};

use ofw_keyslot::{
    ChangeError, Env, FactorKind, Keyring, NoKeystore, OpenError, Password, SlotConfigError,
    SlotId, StoreId,
};
use ofw_secret::Secret;

use crate::entropy::UNLOCK_SECRET_LEN;
use crate::floor::KeychainFloor;
use crate::keychain::{pwslot_prefix, staging_account, KeychainBackend, KeychainDomain};
use crate::root::HardenedRoot;
use crate::states::WalletStates;
use crate::StorageError;

/// Unauthenticated summary returned by [`crate::probe_wallet`] before unlock.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WalletProbe {
    /// The directory is absent or holds no `keyring` file yet.
    Empty,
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
        /// Whether a live or staged keychain unlock secret is present for this wallet.
        has_keychain_unlock: bool,
        /// Whether a non-keychain password slot is also present.
        has_fallback_password: bool,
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

/// Computes the crash-safe staging account name for `dir`.
pub(crate) fn staging_account_for_dir(dir: &Path) -> Result<String, StorageError> {
    Ok(staging_account(&canonical_wallet_path_bytes(dir)?))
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

pub(crate) fn map_change_err(err: ChangeError) -> StorageError {
    match err {
        ChangeError::Locked => StorageError::Locked,
        ChangeError::StoreExists => StorageError::AlreadyExists,
        ChangeError::BelowFloor => StorageError::BelowFloor,
        ChangeError::InvalidSlot(SlotConfigError::Password(e)) => StorageError::Password(e),
        other => StorageError::KeyslotChange(other),
    }
}

/// Reports whether `slot_id` is a single-factor password slot supported by this desktop build.
pub(crate) fn is_password_slot(keyring: &Keyring, slot_id: SlotId) -> bool {
    keyring.slots().iter().any(|s| {
        s.id == slot_id && s.entries.len() == 1 && s.entries[0].kind == FactorKind::Password
    })
}

/// Deletes orphaned `pwslot.<store_id>.*` items for removed slots and any leftover staging item.
pub(crate) fn sweep_orphan_unlock_items(
    store_id: StoreId,
    live_slots: &[SlotId],
    staging_acct: &str,
    keychain: &mut dyn KeychainBackend,
) {
    if !keychain.supports_floor() {
        return;
    }
    let _ = keychain.delete(KeychainDomain::UnlockSecret, staging_acct);
    let Ok(accounts) = keychain.list_accounts(KeychainDomain::UnlockSecret) else {
        return;
    };
    let prefix = pwslot_prefix(store_id);
    for acct in accounts {
        if let Some(slot_hex) = acct.strip_prefix(&prefix) {
            if !live_slots.iter().any(|id| id.to_hex() == slot_hex) {
                let _ = keychain.delete(KeychainDomain::UnlockSecret, &acct);
            }
        }
    }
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
