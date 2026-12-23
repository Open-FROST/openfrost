//! Recovery information for a confirmed deposit or an unverified retirement.

use super::{ChangeError, CleanupIssue, FloorError, IoError, StateError};
use crate::keychain::ItemId;
use core::fmt;

/// Why an existing `enclave-pending` record in an empty root prevented [`crate::Store::create`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PendingRecordIssue {
    /// An earlier create wrote the record (origin `0x01`). Its keyring may have committed and gone
    /// missing since, so no key counts as retired. Restore the keyring, or run erase, which removes
    /// the record and leaves its keys in the Enclave.
    FromCreate,
    /// A change on an existing store wrote the record (origin `0x02`). Restore the keyring, or run
    /// erase, which removes the record and leaves its keys in the Enclave.
    FromChange,
    /// The record is malformed, corrupt or belongs to another platform.
    Invalid,
}

impl fmt::Display for PendingRecordIssue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::FromCreate => {
                f.write_str("the pending record belongs to an earlier store creation")
            }
            Self::FromChange => {
                f.write_str("the pending record belongs to an existing store change")
            }
            Self::Invalid => f.write_str("the pending Enclave key record is invalid"),
        }
    }
}

impl std::error::Error for PendingRecordIssue {}

/// The original change failure when a native item may need recovery.
/// Only `Damaged` and `Cleanup` refer to the old slot. Other cases name the new deposit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeychainPendingCause {
    /// A keyring appeared while creating the store.
    StoreExists,
    /// The disk keyring changed during enrollment.
    StaleStore,
    /// Another generation raised the desktop floor.
    BelowFloor,
    /// The desktop floor could not be read.
    FloorUnreadable(FloorError),
    /// A disk check failed before a write or rollback.
    KeyringUnreadable(IoError),
    /// The new keyring may have committed. The new item may be live.
    Uncertain(IoError),
    /// The change committed but adoption failed before retiring the old item.
    Damaged(StateError),
    /// The change committed but cleanup could not confirm retirement of the old item.
    Cleanup(CleanupIssue),
}

impl fmt::Display for KeychainPendingCause {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::StoreExists => ChangeError::StoreExists,
            Self::StaleStore => ChangeError::StaleStore,
            Self::BelowFloor => ChangeError::BelowFloor,
            Self::FloorUnreadable(e) => ChangeError::FloorUnreadable(e),
            Self::KeyringUnreadable(e) => ChangeError::KeyringUnreadable(e),
            Self::Uncertain(e) => ChangeError::Uncertain(e),
            Self::Damaged(e) => ChangeError::Damaged(e),
            Self::Cleanup(e) => ChangeError::Cleanup(e),
        }
        .fmt(f)
    }
}

impl std::error::Error for KeychainPendingCause {}

impl ChangeError {
    /// Returns whether rollback left Enclave keys that only `enclave-pending` still names.
    pub const fn has_pending_enclave(&self) -> bool {
        matches!(
            self,
            Self::EnclaveRollback { .. }
                | Self::KeychainRollback {
                    enclave_pending: true,
                    ..
                }
        )
    }

    /// Returns both public names when the caller needs to reconcile a native item.
    /// A name alone does not establish that deletion is safe.
    pub fn keychain_names(&self) -> Option<crate::KeychainNames> {
        match *self {
            Self::KeychainPending {
                store, slot, salt, ..
            }
            | Self::KeychainRollback {
                store, slot, salt, ..
            } => Some(crate::keychain_names(store, slot, salt)),
            _ => None,
        }
    }

    pub(crate) fn with_pending_item(self, item: Option<ItemId>) -> Self {
        let Some((store, slot, salt)) = item else {
            return self;
        };
        let cause = match self {
            Self::StoreExists => KeychainPendingCause::StoreExists,
            Self::StaleStore => KeychainPendingCause::StaleStore,
            Self::BelowFloor => KeychainPendingCause::BelowFloor,
            Self::FloorUnreadable(e) => KeychainPendingCause::FloorUnreadable(e),
            Self::KeyringUnreadable(e) => KeychainPendingCause::KeyringUnreadable(e),
            Self::Uncertain(e) => KeychainPendingCause::Uncertain(e),
            Self::Damaged(e) => KeychainPendingCause::Damaged(e),
            Self::Cleanup(e) => KeychainPendingCause::Cleanup(e),
            _ => return self,
        };
        Self::KeychainPending {
            store,
            slot,
            salt,
            cause,
        }
    }
}
