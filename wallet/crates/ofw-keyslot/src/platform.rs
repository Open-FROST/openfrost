//! This module defines platform traits, canonical naming helpers and the environment bundle.

mod errors;
mod key_error;

use std::io;

pub use errors::{FloorError, IoError, StateError};
pub use key_error::KeyError;

use crate::format::{FactorKind, Platform};
use crate::keys::{BindingId, Salt, SlotId, StateKey, StoreId};

/// This prefix starts every sealed state directory name under the store root.
pub const STATE_DIR_PREFIX: &str = "state-";

/// This prefix starts every phone chip-binding alias in Android Keystore.
pub const BIND_ALIAS_PREFIX: &str = "openfrost.bind.";

/// This prefix starts every phone factor-key alias in Android Keystore.
pub const FACTOR_ALIAS_PREFIX: &str = "openfrost.ks.";

/// Formats a state directory name (`state-` plus 16 lowercase hex digits).
pub fn state_dir_name(state_gen: u64) -> String {
    format!("{STATE_DIR_PREFIX}{state_gen:016x}")
}

/// Parses a state directory name (`state-` followed by exactly 16 hex digits) to its value.
///
/// Digits of either case parse, so a re-cased old directory gets swept after a re-key. Callers
/// compare values, never names: every spelling of the live name has the live value, so a
/// case-insensitive file system can't turn another spelling into the live directory.
pub(crate) fn parse_state_name(name: &str) -> Option<u64> {
    let hex = name.strip_prefix(STATE_DIR_PREFIX)?;
    if hex.len() != 16 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u64::from_str_radix(hex, 16).ok()
}

/// Formats the phone binding key alias (`openfrost.bind.<binding_id>`).
pub fn binding_alias(binding_id: BindingId) -> String {
    format!("{BIND_ALIAS_PREFIX}{}", binding_id.to_hex())
}

/// Formats a phone factor key alias (`openfrost.ks.<slot>.<kind>.<salt8>`).
pub fn factor_alias(slot_id: SlotId, kind: FactorKind, salt: Salt) -> String {
    format!(
        "{FACTOR_ALIAS_PREFIX}{}.{:02x}.{}",
        slot_id.to_hex(),
        kind.code(),
        salt.salt8_hex()
    )
}

/// This enum names the role of one hardware HMAC key created in the phone's keystore.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyRole {
    /// This key binds the store to the chip with no prompt while the phone is unlocked.
    Binding,
    /// This factor key requires the phone's lock-screen credential at every use.
    PhonePin,
    /// This factor key requires a Class 3 biometric at every use.
    Fingerprint,
}

/// Supplies phone HMAC operations or a desktop keychain. Unsupported operations fail closed.
///
/// Phone adapters must implement every hardware operation, including cleanup.
///
/// ```compile_fail,E0046
/// struct IncompletePhone;
/// impl ofw_keyslot::Keystore for IncompletePhone {}
/// ```
pub trait Keystore {
    /// Returns the caller's CTAP 2.1 client when configured.
    fn security_key(&mut self) -> Option<&mut dyn crate::SecurityKey> {
        None
    }

    /// Returns the caller's Secure Enclave adapter when configured.
    fn enclave(&mut self) -> Option<&mut dyn crate::SecureEnclave> {
        None
    }

    /// Returns the caller's desktop factor adapter when configured.
    fn keychain(&mut self) -> Option<&mut dyn crate::Keychain> {
        None
    }

    /// Creates a hardware HMAC-SHA256 key under `alias` with the policy for `role`.
    ///
    /// When `alias` already exists, the adapter replaces the key under that alias. This crate
    /// never creates an alias that a live keyring names.
    fn create(&mut self, alias: &str, role: KeyRole) -> Result<(), KeyError>;

    /// Computes HMAC-SHA256 of `message` under `alias` directly into `out` (32 bytes).
    fn answer(&mut self, alias: &str, message: &[u8], out: &mut [u8]) -> Result<(), KeyError>;

    /// Deletes the hardware key named by `alias`, returning `Ok(())` when the alias is absent.
    fn delete(&mut self, alias: &str) -> Result<(), KeyError>;

    /// Lists every alias in the keystore whose name starts with `openfrost.`.
    fn aliases(&mut self) -> Result<Vec<String>, KeyError>;
}

/// This placeholder [`Keystore`] refuses every phone keystore call on desktop platforms.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoKeystore;

impl Keystore for NoKeystore {
    fn create(&mut self, _alias: &str, _role: KeyRole) -> Result<(), KeyError> {
        Err(KeyError::Unavailable)
    }

    fn answer(&mut self, _alias: &str, _message: &[u8], _out: &mut [u8]) -> Result<(), KeyError> {
        Err(KeyError::Unavailable)
    }

    fn delete(&mut self, _alias: &str) -> Result<(), KeyError> {
        Err(KeyError::Unavailable)
    }

    fn aliases(&mut self) -> Result<Vec<String>, KeyError> {
        Err(KeyError::Unavailable)
    }
}

/// This trait manages the store root holding `keyring`, `keyring.tmp`, `enclave-pending` and
/// `state-*` entries.
///
/// Every implementation must hold the store root's exclusive lock for its whole life, releasing
/// that lock only when dropped. The caller must keep one `Root` instance for the whole session,
/// from [`crate::start`] through [`crate::Store::open`] and the final change.
pub trait Root {
    /// Reads at most `MAX_KEYRING_LEN + 1` bytes of `keyring`, or `Ok(None)` when absent.
    fn read_keyring(&mut self) -> Result<Option<Vec<u8>>, IoError>;

    /// Writes `bytes` to `keyring.tmp` and syncs the file to durable storage.
    fn write_temp(&mut self, bytes: &[u8]) -> Result<(), IoError>;

    /// Atomically renames `keyring.tmp` over `keyring`.
    fn replace_keyring(&mut self) -> Result<(), IoError>;

    /// Syncs the root directory so a preceding rename is durable.
    fn sync_root(&mut self) -> Result<(), IoError>;

    /// Syncs the live `keyring` file itself.
    fn sync_keyring(&mut self) -> Result<(), IoError>;

    /// Deletes `keyring.tmp`, succeeding when the file is absent.
    fn delete_temp(&mut self) -> Result<(), IoError>;

    /// Lists every entry name in the root directory that starts with `state-`.
    fn states(&mut self) -> Result<Vec<String>, IoError>;

    /// Recursively removes one `state-*` entry, succeeding when the entry is absent.
    fn erase_state(&mut self, name: &str) -> Result<(), IoError>;

    /// Records `session` as the newest store session on this root, in memory only.
    ///
    /// The crate draws session numbers from one counter for the whole process, so a number never
    /// repeats, even on a second `Root` instance for the same directory.
    fn set_session(&mut self, session: u64);

    /// Returns the newest session recorded on this root, or zero before the first session.
    fn session(&self) -> u64;

    /// Reads at most `MAX_PENDING_LEN + 1` bytes of `enclave-pending`, or `Ok(None)` when absent.
    fn read_pending(&mut self) -> Result<Option<Vec<u8>>, IoError> {
        Ok(None)
    }

    /// Writes `bytes` durably to `enclave-pending` through `enclave-pending.tmp` (`0600`), file
    /// sync, atomic rename and root directory sync.
    ///
    /// Returns `Ok(())` only once the new record is durable. The default refuses writes so a root
    /// without Enclave pending-record storage blocks every Enclave change before creating any key.
    fn write_pending(&mut self, _bytes: &[u8]) -> Result<(), IoError> {
        Err(IoError::new("write_pending", io::ErrorKind::Unsupported))
    }

    /// Removes `enclave-pending` and `enclave-pending.tmp` and syncs the root; absent is success.
    fn delete_pending(&mut self) -> Result<(), IoError> {
        Ok(())
    }
}

/// This trait manages the caller's sealed state (`signer-core` on phone, logs on desktop).
pub trait States {
    /// Writes `state-<state_gen>` from scratch under `key`, syncing every file, directory and root.
    fn write(&mut self, state_gen: u64, key: &StateKey) -> Result<(), StateError>;

    /// Opens `state-<state_gen>` under `key` to verify integrity, then closes the handles.
    fn check(&mut self, state_gen: u64, key: &StateKey) -> Result<(), StateError>;

    /// Opens `state-<state_gen>` under `key`, adopts its handles, and drops the old handles and key.
    fn adopt(&mut self, state_gen: u64, key: &StateKey) -> Result<(), StateError>;
}

/// This trait manages the desktop's per-store version floor in the OS keychain.
pub trait VersionFloor {
    /// Reads the stored generation floor for `store`, returning `Ok(None)` when absent.
    ///
    /// A floor item whose secret is not exactly 8 little-endian bytes reads as `Ok(None)`.
    fn read(&mut self, store: &StoreId) -> Result<Option<u64>, FloorError>;

    /// Raises the stored generation floor for `store` to `max(stored, generation)`.
    ///
    /// Implementations must store the larger of the existing floor and `generation`, and must
    /// never lower an existing floor.
    fn raise(&mut self, store: &StoreId, generation: u64) -> Result<(), FloorError>;
}

/// This struct bundles the platform backends needed by keyslot operations.
pub struct Env<'a> {
    /// This field holds the root directory backend.
    pub root: &'a mut dyn Root,
    /// This field holds the phone keystore, [`crate::DesktopKeystore`] or [`NoKeystore`].
    pub keystore: &'a mut dyn Keystore,
    /// This field holds the sealed state directory backend.
    pub states: &'a mut dyn States,
    /// This field holds the version floor backend. The Mac signer requires one. The desktop wallet
    /// can run without it, and the phone never reads it.
    pub floor: Option<&'a mut dyn VersionFloor>,
}

impl<'a> Env<'a> {
    /// Returns the floor backend that `platform` must consult, if any.
    ///
    /// Without a floor, a restored older keyring opens on the Mac signer, so a missing backend is
    /// an error there.
    pub(crate) fn floor_for(
        &mut self,
        platform: Platform,
    ) -> Result<Option<&mut (dyn VersionFloor + 'a)>, FloorError> {
        if !platform.uses_floor() {
            return Ok(None);
        }
        match self.floor.as_deref_mut() {
            None if platform != Platform::Desktop => Err(FloorError::Unavailable),
            floor => Ok(floor),
        }
    }

    /// Raises the floor of `store` where [`Env::floor_for`] names a backend.
    pub(crate) fn raise_floor(
        &mut self,
        platform: Platform,
        store: &StoreId,
        generation: u64,
    ) -> Result<(), FloorError> {
        match self.floor_for(platform)? {
            Some(floor) => floor.raise(store, generation),
            None => Ok(()),
        }
    }
}
