//! This module defines platform traits, canonical naming helpers and the environment bundle.

use core::fmt;
use std::io;

use crate::format::FactorKind;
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

/// This enum names the error returned by the phone's hardware keystore.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyError {
    /// The user cancelled the authentication prompt.
    Cancelled,
    /// The hardware key was permanently invalidated.
    Voided,
    /// No key exists under the requested alias.
    NotFound,
    /// The phone is currently locked.
    DeviceLocked,
    /// The hardware keystore is unavailable or failed.
    Unavailable,
    /// The key's answer was 32 zero bytes, so the adapter zeroed or never wrote the buffer.
    ///
    /// This crate raises this code after the adapter returns, and an adapter never returns this
    /// code.
    BlankAnswer,
}

impl fmt::Display for KeyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            KeyError::Cancelled => "the hardware key prompt was cancelled",
            KeyError::Voided => "the hardware key was permanently invalidated",
            KeyError::NotFound => "the hardware key alias was not found",
            KeyError::DeviceLocked => "the device is locked",
            KeyError::Unavailable => "the hardware keystore is unavailable",
            KeyError::BlankAnswer => "the hardware key gave a blank answer",
        })
    }
}

impl std::error::Error for KeyError {}

/// This error describes a [`Root`] filesystem failure without carrying paths or secrets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IoError {
    op: &'static str,
    kind: io::ErrorKind,
}

impl IoError {
    /// Creates an [`IoError`] naming the failing operation and I/O error kind.
    pub const fn new(op: &'static str, kind: io::ErrorKind) -> Self {
        Self { op, kind }
    }

    /// Returns the static operation name that failed.
    pub const fn op(self) -> &'static str {
        self.op
    }

    /// Returns the underlying [`io::ErrorKind`].
    pub const fn kind(self) -> io::ErrorKind {
        self.kind
    }

    /// Returns whether another session already holds the store root's exclusive lock.
    pub const fn is_in_use(self) -> bool {
        matches!(
            (self.op.as_bytes(), self.kind),
            (b"lock", io::ErrorKind::WouldBlock)
        )
    }
}

impl fmt::Display for IoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_in_use() {
            return f.write_str("the store is in use");
        }
        write!(f, "root storage failed during {}", self.op)
    }
}

impl std::error::Error for IoError {}

/// This enum describes a [`States`] failure on the caller's sealed state directory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StateError {
    /// Underlying storage I/O failed while writing, checking or adopting state.
    Io,
    /// Sealed state failed integrity or decryption checks under the state key.
    Corrupt,
    /// The state directory backend is unavailable.
    Unavailable,
}

impl fmt::Display for StateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            StateError::Io => "state directory storage failed",
            StateError::Corrupt => "state directory failed authentication or integrity checks",
            StateError::Unavailable => "state directory backend is unavailable",
        })
    }
}

impl std::error::Error for StateError {}

/// This enum describes a desktop [`VersionFloor`] read or update failure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FloorError {
    /// The OS keychain floor store is unavailable.
    Unavailable,
    /// Reading or updating the floor item failed.
    Io,
}

impl fmt::Display for FloorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            FloorError::Unavailable => "the version floor store is unavailable",
            FloorError::Io => "reading or updating the version floor failed",
        })
    }
}

impl std::error::Error for FloorError {}

/// This trait wraps the phone's hardware keys, writing 32-byte HMAC answers into caller buffers.
pub trait Keystore {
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

/// This trait manages the store root holding `keyring`, `keyring.tmp` and `state-*` entries.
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
    /// This field holds the phone hardware keystore backend, or [`NoKeystore`] on desktop.
    pub keystore: &'a mut dyn Keystore,
    /// This field holds the sealed state directory backend.
    pub states: &'a mut dyn States,
    /// This field holds the optional desktop version floor backend.
    pub floor: Option<&'a mut dyn VersionFloor>,
}
