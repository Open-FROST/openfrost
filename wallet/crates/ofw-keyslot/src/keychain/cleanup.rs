//! Wallet copies share a service. Only an explicit removal identifies a native item to retire.

use core::fmt;

use super::KeychainNames;
use crate::{CleanupError, FactorKind, KeyError, Keyring, Keystore, Salt, SlotId, StoreId};

pub(crate) type ItemId = (StoreId, SlotId, Salt);

pub(crate) fn removed_item(kr: &Keyring, id: SlotId) -> Option<ItemId> {
    let slot = kr.slots().iter().find(|slot| slot.id == id)?;
    let entry = slot
        .entries
        .iter()
        .find(|entry| entry.kind == FactorKind::Keychain)?;
    Some((kr.header().store_id, id, entry.salt))
}

/// Why deleting a native keychain item could not be confirmed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeletionIssue {
    /// The keychain failed to delete the item or to check that it is gone.
    Keystore(KeyError),
    /// The item remained present when checked after deletion.
    AliasStillPresent,
}

impl From<DeletionIssue> for CleanupError {
    fn from(issue: DeletionIssue) -> Self {
        match issue {
            DeletionIssue::Keystore(err) => Self::Keystore(err),
            DeletionIssue::AliasStillPresent => Self::AliasStillPresent,
        }
    }
}

impl fmt::Display for DeletionIssue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        CleanupError::from(*self).fmt(f)
    }
}

impl std::error::Error for DeletionIssue {}

impl KeychainNames {
    pub(crate) fn delete_verified(&self, keys: &mut dyn Keystore) -> Result<(), DeletionIssue> {
        let adapter = keys
            .keychain()
            .ok_or(DeletionIssue::Keystore(KeyError::Unavailable))?;
        match adapter.delete(self) {
            Ok(()) | Err(KeyError::NotFound) => {}
            Err(err) => return Err(DeletionIssue::Keystore(err)),
        }
        if adapter.contains(self).map_err(DeletionIssue::Keystore)? {
            return Err(DeletionIssue::AliasStillPresent);
        }
        Ok(())
    }
}
