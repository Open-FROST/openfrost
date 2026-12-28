//! This module defines error types for store changes and enrollment.

mod cause;
mod pending;

pub use cause::{ChangeCause, SlotConfigError};
pub use pending::{KeychainPendingCause, PendingRecordIssue};

use core::fmt;

use crate::platform::{FloorError, IoError, KeyError, StateError};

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
    /// The `enclave-pending` record is invalid or does not match this store.
    PendingRecord,
}

impl fmt::Display for CleanupIssue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Locked => f.write_str("the store session is locked"),
            Self::KeyringChanged => {
                f.write_str("the keyring on disk differs from the keyring this session committed")
            }
            Self::BelowFloor => {
                f.write_str("the keyring generation is below the recorded version floor")
            }
            Self::Io(err) => err.fmt(f),
            Self::Keystore(err) => err.fmt(f),
            Self::StateStillPresent => {
                f.write_str("the old state directory remained after deletion")
            }
            Self::AliasStillPresent => {
                f.write_str("an obsolete factor item or hardware alias remained after deletion")
            }
            Self::Floor(err) => err.fmt(f),
            Self::PendingRecord => f.write_str("the pending Enclave key record is invalid"),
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
    /// An existing `enclave-pending` record in an empty root prevented [`crate::Store::create`].
    /// Without a keyring, [`crate::erase_enclave_keys`] removes only the record. The keys it names
    /// can then stay in the Enclave without use, and the app must tell the user so.
    PendingRecord(PendingRecordIssue),
    /// Nothing committed. Guarded rollback could not verify Enclave key deletion.
    /// Every unverified Enclave key remains recorded in `enclave-pending`.
    EnclaveRollback {
        /// Why rollback could not confirm Enclave deletion or settle the pending record.
        issue: crate::CleanupError,
        /// The staging, creation floor or write failure. Only panic recovery has no cause.
        cause: Option<ChangeCause>,
    },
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
        issue: crate::DeletionIssue,
        /// The staging, creation floor or write failure. Only panic recovery has no cause.
        cause: Option<ChangeCause>,
        /// Whether Enclave keys also remained unverified. `enclave-pending` still names them.
        enclave_pending: bool,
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
    /// `replace_keyring` whose read-back still showed the old keyring.
    KeyringUnreadable(IoError),
    /// The change failed at `replace_keyring` or `sync_root`, or reading `keyring` back after a
    /// failed `replace_keyring` failed. It deleted nothing and locked the store session.
    Uncertain(IoError),
    /// The new keyring committed, step 6 `States::adopt` failed, step 7 did not run and the store
    /// session locked.
    Damaged(StateError),
    /// The new keyring committed and switched in memory, while step 7 cleanup or raising the floor
    /// failed and the session locked.
    Cleanup(CleanupIssue),
}

/// The most bytes a [`ChangeError`] may take. A caller's error that wraps it can add a tag word
/// and still stay below the 128 bytes that Clippy's `result_large_err` allows.
const MAX_CHANGE_ERROR_LEN: usize = 112;
const _: () = assert!(size_of::<ChangeError>() <= MAX_CHANGE_ERROR_LEN);

impl fmt::Display for ChangeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::FloorUnreadable(err) => err.fmt(f),
            Self::InvalidSlot(err) => err.fmt(f),
            Self::NotCommitted(cause) => write!(f, "change did not commit, {cause}"),
            Self::PendingRecord(issue) => {
                write!(f, "cannot create over pending Enclave record, {issue}")
            }
            Self::EnclaveRollback { issue, .. } => {
                write!(f, "no commit, Enclave rollback failed, {issue}")
            }
            Self::KeychainRollback {
                issue,
                enclave_pending,
                ..
            } => fmt_keychain_rollback(f, *issue, *enclave_pending),
            Self::KeychainPending { cause, .. } => write!(f, "keychain item pending, {cause}"),
            Self::KeyringUnreadable(err) => write!(f, "the keyring on disk can't be read, {err}"),
            Self::Uncertain(err) => write!(f, "commit state is uncertain, {err}"),
            Self::Damaged(err) => write!(f, "committed store failed to adopt state, {err}"),
            Self::Cleanup(issue) => write!(f, "post-commit cleanup failed, {issue}"),
            other => f.write_str(unit_error_text(*other)),
        }
    }
}

fn fmt_keychain_rollback(
    f: &mut fmt::Formatter<'_>,
    issue: crate::DeletionIssue,
    enclave_pending: bool,
) -> fmt::Result {
    if enclave_pending {
        write!(
            f,
            "no commit, keychain rollback failed, {issue}; Enclave keys also pending"
        )
    } else {
        write!(f, "no commit, keychain rollback failed, {issue}")
    }
}

fn unit_error_text(err: ChangeError) -> &'static str {
    match err {
        ChangeError::Locked => "the store session is locked",
        ChangeError::StaleFresh => "the change requires a fresh unlock of the current generation",
        ChangeError::StoreExists => "the root already holds a keyring",
        ChangeError::StaleStore => "a newer session opened or the keyring on disk changed",
        ChangeError::BelowFloor => "the keyring generation is below the recorded version floor",
        ChangeError::TooManySlots => "the store already holds the maximum slot count",
        ChangeError::SlotNotFound => "the target slot does not exist",
        ChangeError::LastSlot => "the last slot cannot be removed",
        ChangeError::NoCheckedSlotRemaining => "removing this slot leaves no checked slot",
        ChangeError::GenerationMax => "the keyring generation reached its maximum value",
        _ => "store change failed",
    }
}

impl std::error::Error for ChangeError {}
