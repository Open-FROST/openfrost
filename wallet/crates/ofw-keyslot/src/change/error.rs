//! This module defines error types for store changes and enrollment.

use core::fmt;

use crate::entropy::EntropyError;
use crate::password::PasswordError;
use crate::platform::{FloorError, IoError, KeyError, StateError};

/// This enum names why validating a [`super::NewSlot`] failed before creating any artifact.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlotConfigError {
    /// The factor count is zero or exceeds the 7-factor limit.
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
            SlotConfigError::BadFactorCount => {
                f.write_str("the slot factor count is outside the allowed range")
            }
            SlotConfigError::DisallowedFactor => {
                f.write_str("the slot contains a factor not allowed on this platform")
            }
            SlotConfigError::DuplicateFactorKind => f.write_str("the slot repeats a factor kind"),
            SlotConfigError::Password(err) => err.fmt(f),
        }
    }
}

impl std::error::Error for SlotConfigError {}

/// This enum names the cause of a [`ChangeError::NotCommitted`] failure before `replace_keyring`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeCause {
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
    /// Two queries to the phone binding key returned different answers while sealing.
    BindingAnswerMismatch,
    /// Sealing an HPKE wrap failed.
    WrapSealFailed,
    /// Re-parsing or validating the staged keyring bytes failed.
    ValidationFailed,
    /// Enrollment's second factor pass did not reproduce the target master key.
    EnrollmentFailed,
}

impl fmt::Display for ChangeCause {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ChangeCause::Entropy(err) => err.fmt(f),
            ChangeCause::Keystore(err) => err.fmt(f),
            ChangeCause::Io(err) => err.fmt(f),
            ChangeCause::State(err) => err.fmt(f),
            ChangeCause::Password(err) => err.fmt(f),
            ChangeCause::SlotIdCollision => {
                f.write_str("the drawn slot identifier collided with an existing slot")
            }
            ChangeCause::BindingIdCollision => {
                f.write_str("the drawn binding identifier collided with the current binding key")
            }
            ChangeCause::BindingAnswerMismatch => {
                f.write_str("the phone binding key returned two different answers")
            }
            ChangeCause::WrapSealFailed => f.write_str("sealing a slot wrap failed"),
            ChangeCause::ValidationFailed => f.write_str("validating the staged keyring failed"),
            ChangeCause::EnrollmentFailed => {
                f.write_str("enrollment verification failed on the second factor check")
            }
        }
    }
}

impl std::error::Error for ChangeCause {}

/// This enum names the cause of a [`ChangeError::Cleanup`] failure during step 7 after commit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CleanupIssue {
    /// The store session locked before post-commit cleanup ran.
    Locked,
    /// The keyring on disk differs from the keyring this session committed, so step 7 deleted
    /// nothing and locked the session.
    KeyringChanged,
    /// The desktop version floor is above this session's generation, so step 7 deleted nothing
    /// and locked the session.
    BelowFloor,
    /// A root filesystem operation failed while listing, reading or erasing old state.
    Io(IoError),
    /// The phone hardware keystore failed while deleting or listing old aliases.
    Keystore(KeyError),
    /// An old state directory remained present when checked after deletion.
    StateStillPresent,
    /// An obsolete hardware key alias remained present when checked after deletion.
    AliasStillPresent,
    /// Reading or raising the desktop version floor failed, and the store session locked.
    Floor(FloorError),
}

impl fmt::Display for CleanupIssue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CleanupIssue::Locked => f.write_str("the store session is locked"),
            CleanupIssue::KeyringChanged => {
                f.write_str("the keyring on disk differs from the keyring this session committed")
            }
            CleanupIssue::BelowFloor => {
                f.write_str("the keyring generation is below the recorded version floor")
            }
            CleanupIssue::Io(err) => err.fmt(f),
            CleanupIssue::Keystore(err) => err.fmt(f),
            CleanupIssue::StateStillPresent => {
                f.write_str("the old state directory remained after deletion")
            }
            CleanupIssue::AliasStillPresent => {
                f.write_str("an obsolete hardware key alias remained after deletion")
            }
            CleanupIssue::Floor(err) => err.fmt(f),
        }
    }
}

impl std::error::Error for CleanupIssue {}

/// This enum describes how a store change refused, aborted or failed during or after commit.
///
/// [`crate::Store::create`] returns no store on any error, so it has no session to lock. A
/// variant that says the session locked means, for `create`, only that nothing stays open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeError {
    /// The store session locked after an earlier failure and must be opened again.
    Locked,
    /// The supplied [`crate::Fresh`] proof came from another store or an older generation.
    StaleFresh,
    /// The root already holds a keyring, so creating a store there would overwrite a live store.
    StoreExists,
    /// A newer session opened on this root or the keyring on disk changed, so the session locked.
    StaleStore,
    /// The desktop version floor is above this session's generation, so the session locked.
    BelowFloor,
    /// Reading the desktop version floor failed before commit, so the session locked.
    FloorUnreadable(FloorError),
    /// The new slot configuration was refused before creating any artifact.
    InvalidSlot(SlotConfigError),
    /// Adding another slot would exceed the 16-slot limit.
    TooManySlots,
    /// The target slot identifier does not exist in this store.
    SlotNotFound,
    /// Removing the store's only remaining slot is refused.
    LastSlot,
    /// Removing this slot leaves no remaining slot whose keys passed the app's start-up check in
    /// `passed_check`.
    NoCheckedSlotRemaining,
    /// The store generation reached `u64::MAX`, so no further writes are possible.
    GenerationMax,
    /// The change failed before `replace_keyring`, leaving the old store intact while rolling back
    /// created artifacts.
    NotCommitted(ChangeCause),
    /// Reading `keyring` failed before the commit, or in the rollback after a failed
    /// `replace_keyring` whose read-back still showed the old keyring. The change couldn't check
    /// that this session still owns the store, so it deleted nothing, left what it made for the
    /// next unlock's cleanup and locked the store session.
    KeyringUnreadable(IoError),
    /// The change failed at `replace_keyring` or `sync_root`, or reading `keyring` back after a
    /// failed `replace_keyring` failed. It deleted nothing and locked the store session.
    Uncertain(IoError),
    /// The new keyring committed, step 6 `States::adopt` failed, step 7 did not run and the store
    /// session locked.
    Damaged(StateError),
    /// The new keyring committed and switched in memory, while step 7 cleanup or raising the floor
    /// failed, so the store session locked and the next unlock's cleanup retries.
    Cleanup(CleanupIssue),
}

impl fmt::Display for ChangeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ChangeError::Locked => f.write_str("the store session is locked"),
            ChangeError::StaleFresh => {
                f.write_str("the change requires a fresh unlock of the current generation")
            }
            ChangeError::StoreExists => f.write_str("the root already holds a keyring"),
            ChangeError::StaleStore => {
                f.write_str("a newer session opened or the keyring on disk changed")
            }
            ChangeError::BelowFloor => {
                f.write_str("the keyring generation is below the recorded version floor")
            }
            ChangeError::FloorUnreadable(err) => err.fmt(f),
            ChangeError::InvalidSlot(err) => err.fmt(f),
            ChangeError::TooManySlots => {
                f.write_str("the store already holds the maximum slot count")
            }
            ChangeError::SlotNotFound => f.write_str("the target slot does not exist"),
            ChangeError::LastSlot => f.write_str("the last slot cannot be removed"),
            ChangeError::NoCheckedSlotRemaining => {
                f.write_str("removing this slot leaves no checked slot")
            }
            ChangeError::GenerationMax => {
                f.write_str("the keyring generation reached its maximum value")
            }
            ChangeError::NotCommitted(cause) => write!(f, "change did not commit, {cause}"),
            ChangeError::KeyringUnreadable(err) => {
                write!(f, "the keyring on disk can't be read, {err}")
            }
            ChangeError::Uncertain(err) => write!(f, "commit state is uncertain, {err}"),
            ChangeError::Damaged(err) => write!(f, "committed store failed to adopt state, {err}"),
            ChangeError::Cleanup(issue) => write!(f, "post-commit cleanup failed, {issue}"),
        }
    }
}

impl std::error::Error for ChangeError {}
