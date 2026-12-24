//! Pre-commit slot configuration and staging causes for [`super::ChangeError`].

use core::fmt;

use crate::entropy::EntropyError;
use crate::password::PasswordError;
use crate::platform::{FloorError, IoError, KeyError, StateError};

/// This enum names why validating a [`crate::NewSlot`] failed before creating any artifact.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlotConfigError {
    /// The factor count or security key count is out of bounds.
    BadFactorCount,
    /// A factor kind is not allowed on the store's platform.
    DisallowedFactor,
    /// Two factors in the slot have the same single-use kind.
    DuplicateFactorKind,
    /// A password factor failed validation before enrollment started.
    Password(PasswordError),
}

impl fmt::Display for SlotConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadFactorCount => {
                f.write_str("the slot factor count is outside the allowed range")
            }
            Self::DisallowedFactor => {
                f.write_str("the slot contains a factor not allowed on this platform")
            }
            Self::DuplicateFactorKind => f.write_str("the slot repeats a factor kind"),
            Self::Password(err) => err.fmt(f),
        }
    }
}

impl std::error::Error for SlotConfigError {}

/// The cause of a failed change before commit, including a failed creation floor check.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeCause {
    /// A desktop floor record already exists for the new store id.
    FloorExists,
    /// The final desktop floor read failed during creation.
    FloorUnreadable(FloorError),
    /// Drawing randomness from [`crate::Entropy`] failed.
    Entropy(EntropyError),
    /// A platform factor or hardware key operation failed.
    Keystore(KeyError),
    /// A root filesystem operation failed before the rename.
    Io(IoError),
    /// Writing or checking the new state directory failed before the rename.
    State(StateError),
    /// Password derivation failed during enrollment.
    Password(PasswordError),
    /// The drawn slot identifier collided with an existing slot identifier.
    SlotIdCollision,
    /// The drawn binding identifier collided with the current binding key.
    BindingIdCollision,
    /// Two queries to the chip binding key returned different answers while sealing.
    BindingAnswerMismatch,
    /// Sealing an HPKE wrap failed.
    WrapSealFailed,
    /// Re-parsing or validating the staged keyring bytes failed.
    ValidationFailed,
    /// Enrollment's second factor pass did not reproduce the target master key.
    EnrollmentFailed,
    /// The existing `enclave-pending` record is invalid or belongs to another store or platform.
    PendingRecord,
    /// Adding this change's Enclave keys would exceed the 64-entry pending record cap.
    PendingBacklog,
    /// Forgetting `enclave-pending` was refused because the record is valid for this store.
    ValidPendingRecord,
}

impl fmt::Display for ChangeCause {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::FloorUnreadable(err) => err.fmt(f),
            Self::Entropy(err) => err.fmt(f),
            Self::Keystore(err) => err.fmt(f),
            Self::Io(err) => err.fmt(f),
            Self::State(err) => err.fmt(f),
            Self::Password(err) => err.fmt(f),
            other => f.write_str(cause_text(*other)),
        }
    }
}

fn cause_text(cause: ChangeCause) -> &'static str {
    match cause {
        ChangeCause::FloorExists => "the new store already has a floor record",
        ChangeCause::SlotIdCollision => "the drawn slot identifier collided with an existing slot",
        ChangeCause::BindingIdCollision => {
            "the drawn binding identifier collided with the current binding key"
        }
        ChangeCause::BindingAnswerMismatch => "the chip binding key returned two different answers",
        ChangeCause::WrapSealFailed => "sealing a slot wrap failed",
        ChangeCause::ValidationFailed => "validating the staged keyring failed",
        ChangeCause::EnrollmentFailed => {
            "enrollment verification failed on the second factor check"
        }
        ChangeCause::PendingRecord => "the pending Enclave key record is invalid for this store",
        ChangeCause::PendingBacklog => "the pending Enclave key record reached its 64-entry cap",
        ChangeCause::ValidPendingRecord => "cannot forget a valid pending Enclave key record",
        _ => "change did not commit",
    }
}

impl std::error::Error for ChangeCause {}
