//! This module defines public unlock inputs, missing-floor policy and open errors.

use core::fmt;

use crate::cleanup::CleanupError;
use crate::format::FactorKind;
use crate::password::{Password, PasswordError};
use crate::platform::{FloorError, IoError, KeyError};
use crate::slot_set::SlotSetError;

/// This enum records the user's answer when the desktop keychain works but holds no floor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MissingFloor {
    /// Opening is refused until the user confirms opening without a recorded floor.
    Refuse,
    /// Opening proceeds without a recorded floor, for use only after the user confirms opening
    /// with no floor so [`crate::Store::open`] can record a new floor during cleanup.
    Accept,
}

/// This struct carries user-supplied unlock secrets for one [`crate::Store::open`] attempt.
#[derive(Default)]
pub struct Inputs<'a> {
    /// This field holds the app or wallet password when opening a slot with a password factor.
    pub password: Option<&'a Password>,
}

impl fmt::Debug for Inputs<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Inputs(..)")
    }
}

/// This enum names why opening a keyslot failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenError {
    /// The store session locked after an earlier failure or a newer session and must be opened
    /// again.
    Locked,
    /// Reading the desktop version floor failed, so the store is refused before any factor runs.
    FloorUnreadable(FloorError),
    /// The desktop keyring generation is below the recorded version floor.
    BelowFloor,
    /// The desktop version floor item is missing and the user has not confirmed opening.
    FloorMissing,
    /// The keyring on disk differs from the keyring being opened or re-authenticated.
    KeyringChanged,
    /// Reading the keyring from root storage failed before factors ran.
    Io(IoError),
    /// The requested slot identifier is not present in the keyring.
    SlotNotFound,
    /// The slot holds a factor kind unsupported in this build (security key or Touch ID).
    UnsupportedFactor(FactorKind),
    /// Opening this slot requires a password, while none was provided in [`Inputs`].
    MissingPassword,
    /// The provided password failed validation or derivation.
    Password(PasswordError),
    /// A platform factor failed, including a keychain read or length check.
    FactorKey(KeyError),
    /// The phone chip-binding key failed.
    BindingKey(KeyError),
    /// The HPKE wrap failed to open.
    WrapFailed,
    /// The sealed slot set failed decryption or a post-open consistency check.
    SlotSet(SlotSetError),
    /// A safety check or sync in post-unlock cleanup failed, so the opened store was dropped and
    /// every secret wiped.
    Cleanup(CleanupError),
}

impl fmt::Display for OpenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            OpenError::Locked => f.write_str("the store session is locked"),
            OpenError::FloorUnreadable(err) => err.fmt(f),
            OpenError::BelowFloor => {
                f.write_str("the keyring generation is below the recorded version floor")
            }
            OpenError::FloorMissing => {
                f.write_str("the desktop version floor item is missing and requires confirmation")
            }
            OpenError::KeyringChanged => {
                f.write_str("the keyring on disk differs from the expected keyring")
            }
            OpenError::Io(err) => err.fmt(f),
            OpenError::SlotNotFound => f.write_str("the requested slot does not exist"),
            OpenError::UnsupportedFactor(_) => {
                f.write_str("this build does not support that factor kind")
            }
            OpenError::MissingPassword => f.write_str("opening this slot requires a password"),
            OpenError::Password(err) => err.fmt(f),
            OpenError::FactorKey(err) => err.fmt(f),
            OpenError::BindingKey(err) => err.fmt(f),
            OpenError::WrapFailed => f.write_str("the factors are wrong or the file is damaged"),
            OpenError::SlotSet(err) => err.fmt(f),
            OpenError::Cleanup(err) => err.fmt(f),
        }
    }
}

impl std::error::Error for OpenError {}
