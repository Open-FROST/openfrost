//! This module defines error types for store changes and enrollment.

mod pending;
pub use pending::KeychainPendingCause;

use core::fmt;

use crate::entropy::EntropyError;
use crate::password::PasswordError;
use crate::platform::{FloorError, IoError, KeyError, StateError};

/// This enum names why validating a [`super::NewSlot`] failed before creating any artifact.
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
            ChangeCause::FloorExists => f.write_str("the new store already has a floor record"),
            ChangeCause::FloorUnreadable(err) => err.fmt(f),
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
    /// The platform failed to delete or list old items.
    Keystore(KeyError),
    /// An old state directory remained present when checked after deletion.
    StateStillPresent,
    /// An obsolete factor item or hardware alias remained present when checked after deletion.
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
                f.write_str("an obsolete factor item or hardware alias remained after deletion")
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
    /// Nothing committed. Guarded rollback could not verify Enclave key deletion.
    EnclaveRollback(crate::CleanupError),
    /// Nothing committed. Guarded rollback could not confirm deletion of a new item.
    /// Reconstruct its public names with [`crate::keychain_names`] for recovery.
    KeychainRollback {
        /// The new item's store.
        store: crate::StoreId,
        /// The newly enrolled slot.
        slot: crate::SlotId,
        /// The factor salt for that slot.
        salt: crate::Salt,
        /// Why rollback could not confirm deletion.
        issue: crate::CleanupError,
        /// The staging, creation floor or write failure. Only panic recovery has no cause.
        cause: Option<ChangeCause>,
    },
    /// A guard refused deletion, the commit is uncertain or the old item may remain.
    /// Use [`ChangeError::keychain_names`] for recovery. Resolve ownership and commit
    /// state before deleting anything. The item may still open a live store.
    KeychainPending {
        /// The item's store.
        store: crate::StoreId,
        /// The item's slot.
        slot: crate::SlotId,
        /// The factor salt for that slot.
        salt: crate::Salt,
        /// Why the item needs attention and whether it belongs to the old slot.
        cause: KeychainPendingCause,
    },
    /// Reading `keyring` failed before the commit, or in the rollback after a failed
    /// `replace_keyring` whose read-back still showed the old keyring. The change couldn't check
    /// that this session still owns the store, so it left all artifacts in place and locked
    /// the store session.
    KeyringUnreadable(IoError),
    /// The change failed at `replace_keyring` or `sync_root`, or reading `keyring` back after a
    /// failed `replace_keyring` failed. It deleted nothing and locked the store session.
    Uncertain(IoError),
    /// The new keyring committed, step 6 `States::adopt` failed, step 7 did not run and the store
    /// session locked.
    Damaged(StateError),
    /// The new keyring committed and switched in memory, while step 7 cleanup or raising the floor
    /// failed and the session locked. The next unlock retries state, phone keys and floor.
    /// An unconfirmed native retirement gives [`ChangeError::KeychainPending`] instead.
    Cleanup(CleanupIssue),
}

impl fmt::Display for ChangeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Locked => "the store session is locked",
            Self::StaleFresh => "the change requires a fresh unlock of the current generation",
            Self::StoreExists => "the root already holds a keyring",
            Self::StaleStore => "a newer session opened or the keyring on disk changed",
            Self::BelowFloor => "the keyring generation is below the recorded version floor",
            Self::TooManySlots => "the store already holds the maximum slot count",
            Self::SlotNotFound => "the target slot does not exist",
            Self::LastSlot => "the last slot cannot be removed",
            Self::NoCheckedSlotRemaining => "removing this slot leaves no checked slot",
            Self::GenerationMax => "the keyring generation reached its maximum value",
            Self::FloorUnreadable(err) => return err.fmt(f),
            Self::InvalidSlot(err) => return err.fmt(f),
            Self::NotCommitted(cause) => return write!(f, "change did not commit, {cause}"),
            Self::EnclaveRollback(e) => return write!(f, "Enclave rollback failed, {e}"),
            Self::KeychainRollback { issue, .. } => {
                return write!(f, "no commit, keychain rollback failed, {issue}")
            }
            Self::KeychainPending { cause, .. } => {
                return write!(f, "keychain item pending, {cause}")
            }
            Self::KeyringUnreadable(err) => {
                return write!(f, "the keyring on disk can't be read, {err}")
            }
            Self::Uncertain(err) => return write!(f, "commit state is uncertain, {err}"),
            Self::Damaged(err) => return write!(f, "committed store failed to adopt state, {err}"),
            Self::Cleanup(issue) => return write!(f, "post-commit cleanup failed, {issue}"),
        })
    }
}

impl std::error::Error for ChangeError {}
