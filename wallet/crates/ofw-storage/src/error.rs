//! Redacted error and warning types for wallet storage, binary format parsing and keychain access.

#![forbid(unsafe_code)]

use std::fmt;
use std::io;

use ofw_keyslot::{ChangeError, OpenError, PasswordError, StartError};

/// Non-fatal backup exclusion warning observed while opening or creating a wallet directory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackupWarning {
    /// Setting the macOS Time Machine exclusion extended attribute failed.
    TimeMachineExclusionFailed(io::ErrorKind),
}

impl fmt::Display for BackupWarning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TimeMachineExclusionFailed(_) => {
                f.write_str("could not set the Time Machine backup exclusion attribute")
            }
        }
    }
}

/// Redacted error returned by a keychain backend without carrying account names or secret bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeychainError {
    /// No keychain item exists for the requested domain and account.
    NotFound,
    /// The OS keychain backend is unavailable or missing required access.
    Unavailable,
    /// The keychain is locked or the user denied access to the item.
    AuthFailed,
    /// A keychain item with the same primary attributes already exists.
    DuplicateItem,
    /// A service prefix, account name or item value violated keychain input rules.
    InvalidInput,
    /// The keychain returned an unexpected CoreFoundation object type or oversized payload.
    InvalidData,
    /// The macOS Security framework returned another `OSStatus` error code.
    OsError(i32),
}

impl fmt::Display for KeychainError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound => f.write_str("the keychain item was not found"),
            Self::Unavailable => f.write_str("the keychain backend is unavailable"),
            Self::AuthFailed => f.write_str("keychain authentication or access failed"),
            Self::DuplicateItem => f.write_str("the keychain item already exists"),
            Self::InvalidInput => f.write_str("the keychain request held invalid input"),
            Self::InvalidData => f.write_str("the keychain returned unexpected data"),
            Self::OsError(code) => write!(f, "the OS keychain returned status {code}"),
        }
    }
}

impl std::error::Error for KeychainError {}

#[cfg(target_os = "macos")]
impl KeychainError {
    /// Maps a macOS `Security.framework` `OSStatus` code to a redacted [`KeychainError`].
    pub(crate) const fn from_mac_os_status(status: i32) -> Self {
        match status {
            -25300 => Self::NotFound,
            -25299 => Self::DuplicateItem,
            -25293 | -25308 | -128 => Self::AuthFailed,
            -25291 | -25294 | -25295 | -34018 => Self::Unavailable,
            -50 => Self::InvalidInput,
            other => Self::OsError(other),
        }
    }
}

/// Redacted error returned when parsing or encoding `OFWS` envelopes or `OFWL` plaintext logs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormatError {
    /// The input is shorter than the required header or envelope framing.
    TooShort,
    /// The input or encoded state exceeds the allowed byte cap.
    TooLarge,
    /// The magic bytes do not match `OFWS` or `OFWL`.
    BadMagic,
    /// The format version byte is not supported by this build.
    UnsupportedVersion,
    /// The stored `RekeyClock` header holds invalid flags or negative timestamps.
    BadClock,
    /// A sequence number is zero, non-increasing, past `next_seq` or at `u64::MAX`.
    BadSequence,
    /// A record carries an unknown kind tag.
    UnknownRecordKind,
    /// Trailing bytes remain after the declared record count.
    TrailingBytes,
    /// A record header or payload ends before its declared length.
    Truncated,
    /// A unique record kind or key appears more than once.
    DuplicateRecord,
    /// A count or payload byte length exceeds its configured cap.
    LimitExceeded,
    /// A record key is empty, too long or contains disallowed characters.
    InvalidKey,
    /// A TLS pin record holds an invalid server name, kind byte or digest length.
    InvalidPin,
    /// A stored wallet snapshot header is malformed or non-canonical.
    InvalidSnapshot,
    /// Allocating a bounded secret buffer failed.
    Capacity,
}

impl FormatError {
    fn message(self) -> &'static str {
        match self {
            Self::TooShort => "sealed wallet data is shorter than the minimum header",
            Self::TooLarge => "sealed wallet data exceeds the maximum allowed size",
            Self::BadMagic => "sealed wallet data has invalid magic bytes",
            Self::UnsupportedVersion => "sealed wallet data uses an unsupported version",
            Self::BadClock => "wallet log holds an invalid re-key clock record",
            Self::BadSequence => "wallet log holds an invalid record sequence number",
            Self::UnknownRecordKind => "wallet log holds an unknown record kind",
            Self::TrailingBytes => "wallet log holds unexpected trailing bytes",
            Self::Truncated => "wallet log ends before a declared record finishes",
            Self::DuplicateRecord => "wallet log holds a duplicate unique record",
            Self::LimitExceeded => "wallet log exceeds a record count or size limit",
            Self::InvalidKey => "wallet record key is invalid",
            Self::InvalidPin => "wallet TLS pin record is invalid",
            Self::InvalidSnapshot => "wallet snapshot header is malformed or non-canonical",
            Self::Capacity => "could not allocate a bounded secret buffer",
        }
    }
}

impl fmt::Display for FormatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.message())
    }
}

impl std::error::Error for FormatError {}

/// Redacted error returned by wallet storage operations without carrying paths or secrets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StorageError {
    /// The wallet session is locked and its secrets have been wiped.
    Locked,
    /// A post-rename directory sync failed, so further writes are blocked until reopen.
    Poisoned,
    /// Another session already holds the exclusive lock on this wallet directory.
    InUse,
    /// The wallet directory or its keyring file does not exist.
    NotFound,
    /// Wallet fragments exist without a keyring or erase record.
    NeedsRecovery,
    /// A wallet keyring already exists in the target directory.
    AlreadyExists,
    /// An erase record is present, so the wallet refuses everything but [`crate::erase_wallet`].
    ErasePending,
    /// The desktop version floor is absent, and the caller did not confirm an open without a floor.
    MissingFloor,
    /// The keyring generation is below the recorded desktop version floor.
    BelowFloor,
    /// The supplied password or keychain secret did not unlock any slot.
    WrongCredentials,
    /// No keychain unlock secret matched any slot of this wallet.
    NoKeychainSlot,
    /// A slot requires a factor kind that this build does not support.
    UnsupportedFactor,
    /// A caller supplied an invalid path, password, key or oversized payload.
    InvalidInput,
    /// The wallet snapshot belongs to a different descriptor or Bitcoin network than this folder.
    WalletMismatch,
    /// A filesystem operation failed, recorded only by static operation name and error kind.
    Io(&'static str, io::ErrorKind),
    /// A keychain operation failed.
    Keychain(KeychainError),
    /// Parsing or encoding wallet state failed.
    Format(FormatError),
    /// Authenticated decryption of the sealed state file failed.
    AuthFailed,
    /// Reading randomness from the operating system failed.
    Entropy,
    /// Inspecting the keyring store root failed.
    KeyslotStart(StartError),
    /// Opening or re-authenticating a keyslot failed.
    KeyslotOpen(OpenError),
    /// Creating or modifying the keyring failed.
    KeyslotChange(ChangeError),
    /// Password validation or derivation failed.
    Password(PasswordError),
    /// The wallet folder's mode is no longer `0700`. The message names the user's fix, `chmod 700`.
    /// A folder that keeps every owner bit can also go back to `0700` through
    /// [`crate::repair_wallet_permissions`], after the user confirms the repair.
    PermissionsChanged,
    /// The process umask cleared an owner bit of a folder or file that storage made. Storage
    /// removes the empty entry, and the app asks for a umask that keeps the owner's bits, such as
    /// `077` or `022`.
    RestrictiveUmask,
    /// Create deleted its erase record, but the folder's sync after the deletion failed, so create
    /// hands out no wallet. After a power loss the folder holds either the record or the whole new
    /// wallet. The app tells the user that create may not have finished and probes the folder
    /// again. An erase then removes the first, and an open finds the second.
    CreateNotDurable,
}

const MODE_REPAIR: &str = "the wallet folder's mode changed, so run chmod 700 on the folder";
const WALLET_MISMATCH: &str = "the wallet snapshot belongs to a different descriptor or network";

impl StorageError {
    fn static_message(self) -> Option<&'static str> {
        match self {
            Self::Locked => Some("the wallet storage session is locked"),
            Self::Poisoned => Some("wallet storage hit an uncertain sync and must reopen"),
            Self::InUse => Some("the wallet directory is already open"),
            Self::NotFound => Some("the wallet directory or keyring was not found"),
            Self::NeedsRecovery => Some("restore the missing wallet keyring before opening"),
            Self::AlreadyExists => Some("a wallet already exists in this directory"),
            Self::ErasePending => Some("an unfinished erase must run again"),
            Self::MissingFloor => Some("the version floor is missing"),
            Self::BelowFloor => Some("the wallet generation is below the floor"),
            Self::WrongCredentials => Some("wrong credentials or damaged wallet"),
            Self::NoKeychainSlot => Some("no keychain unlock item matches this wallet"),
            Self::UnsupportedFactor => Some("this unlock factor is not supported"),
            Self::InvalidInput => Some("the wallet storage request held invalid input"),
            Self::WalletMismatch => Some(WALLET_MISMATCH),
            Self::AuthFailed => Some("the sealed wallet file failed authentication"),
            Self::Entropy => Some("reading operating-system randomness failed"),
            Self::PermissionsChanged => Some(MODE_REPAIR),
            Self::RestrictiveUmask => Some("the umask clears an owner bit of new entries"),
            Self::CreateNotDurable => Some("create may not have finished"),
            Self::Io(..)
            | Self::Keychain(_)
            | Self::Format(_)
            | Self::KeyslotStart(_)
            | Self::KeyslotOpen(_)
            | Self::KeyslotChange(_)
            | Self::Password(_) => None,
        }
    }
}

impl fmt::Display for StorageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(msg) = self.static_message() {
            return f.write_str(msg);
        }
        match self {
            Self::Io(op, _) => write!(f, "wallet filesystem operation failed during {op}"),
            Self::Keychain(err) => err.fmt(f),
            Self::Format(err) => err.fmt(f),
            Self::KeyslotStart(err) => err.fmt(f),
            Self::KeyslotOpen(err) => err.fmt(f),
            Self::KeyslotChange(err) => err.fmt(f),
            Self::Password(err) => err.fmt(f),
            _ => Ok(()),
        }
    }
}

impl std::error::Error for StorageError {}

impl From<KeychainError> for StorageError {
    fn from(err: KeychainError) -> Self {
        Self::Keychain(err)
    }
}

impl From<FormatError> for StorageError {
    fn from(err: FormatError) -> Self {
        Self::Format(err)
    }
}

impl From<PasswordError> for StorageError {
    fn from(err: PasswordError) -> Self {
        Self::Password(err)
    }
}
