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

/// Names the part of a committed create that didn't finish. Every variant leaves a wallet that
/// opens. A fallback create that stops at `Commit` or `KeychainItem` has no fallback password.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Incomplete {
    /// `ofw-keyslot` committed the keyring, and then adoption, cleanup or the floor raise failed.
    /// The staging item keeps a keychain secret, and the next open finishes the commit.
    Commit(ChangeError),
    /// Create couldn't promote the keychain secret. The staging item keeps the secret, and the
    /// next keychain open promotes the secret.
    KeychainItem(KeychainError),
    /// Create didn't add the fallback password. The wallet opens with its keychain item, and the
    /// app offers to add the password.
    FallbackPassword,
    /// Create added the fallback password, and then the change's adoption or cleanup failed. The
    /// wallet opens with either slot, and the next open finishes the change.
    FallbackCommitted(ChangeError),
    /// Create couldn't tell whether the fallback password reached the keyring. The app opens the
    /// wallet and checks the slot count before the app offers the password again.
    FallbackUnconfirmed(ChangeError),
}

impl fmt::Display for Incomplete {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Commit(_) => "the wallet's first commit didn't finish",
            Self::KeychainItem(_) => "the keychain unlock item wasn't finished",
            Self::FallbackPassword => "the fallback password wasn't added",
            Self::FallbackCommitted(_) => "the fallback password's commit didn't finish",
            Self::FallbackUnconfirmed(_) => "the fallback password couldn't be confirmed",
        })
    }
}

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
    /// Create made the wallet but couldn't finish. The wallet stays, and the cause names the
    /// missing part.
    CreatedIncomplete(Incomplete),
    /// The wallet folder's mode is no longer `0700`. The app asks the user to confirm a repair and
    /// then calls [`crate::repair_wallet_permissions`].
    PermissionsChanged,
    /// The process umask kept create from opening the folder that create made. Other systems need
    /// the owner's read bit, and macOS needs the owner's search bit. Create removes the empty
    /// folder, and the app asks for a umask that keeps the owner's bits, such as `077`.
    RestrictiveUmask,
}

impl fmt::Display for StorageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Locked => f.write_str("the wallet storage session is locked"),
            Self::Poisoned => f.write_str("wallet storage hit an uncertain sync and must reopen"),
            Self::InUse => f.write_str("the wallet directory is already open"),
            Self::NotFound => f.write_str("the wallet directory or keyring was not found"),
            Self::AlreadyExists => f.write_str("a wallet already exists in this directory"),
            Self::ErasePending => f.write_str("an unfinished erase must run again"),
            Self::MissingFloor => f.write_str("the version floor is missing"),
            Self::BelowFloor => f.write_str("the wallet generation is below the floor"),
            Self::WrongCredentials => f.write_str("wrong credentials or damaged wallet"),
            Self::NoKeychainSlot => f.write_str("no keychain unlock item matches this wallet"),
            Self::UnsupportedFactor => f.write_str("this unlock factor is not supported"),
            Self::InvalidInput => f.write_str("the wallet storage request held invalid input"),
            Self::AuthFailed => f.write_str("the sealed wallet file failed authentication"),
            Self::Entropy => f.write_str("reading operating-system randomness failed"),
            Self::Io(op, _) => write!(f, "wallet filesystem operation failed during {op}"),
            Self::Keychain(err) => err.fmt(f),
            Self::Format(err) => err.fmt(f),
            Self::KeyslotStart(err) => err.fmt(f),
            Self::KeyslotOpen(err) => err.fmt(f),
            Self::KeyslotChange(err) => err.fmt(f),
            Self::Password(err) => err.fmt(f),
            Self::CreatedIncomplete(part) => write!(f, "create made the wallet, but {part}"),
            Self::PermissionsChanged => f.write_str("the wallet folder's permissions changed"),
            Self::RestrictiveUmask => f.write_str("the umask keeps the owner from a new folder"),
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
