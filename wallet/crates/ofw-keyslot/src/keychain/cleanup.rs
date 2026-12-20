//! Wallet copies share a service. Only an explicit removal identifies a native item to retire.

use super::{keychain_names, KeychainNames};
use crate::{CleanupError, FactorKind, KeyError, Keyring, Keystore, SlotId};

impl KeychainNames {
    pub(crate) fn removed(kr: &Keyring, id: SlotId) -> Option<Self> {
        let slot = kr.slots().iter().find(|slot| slot.id == id)?;
        let entry = slot
            .entries
            .iter()
            .find(|entry| entry.kind == FactorKind::Keychain)?;
        Some(keychain_names(kr.header().store_id, id, entry.salt))
    }

    pub(crate) fn delete_verified(&self, keys: &mut dyn Keystore) -> Result<(), CleanupError> {
        let adapter = keys
            .keychain()
            .ok_or(CleanupError::Keystore(KeyError::Unavailable))?;
        match adapter.delete(self) {
            Ok(()) | Err(KeyError::NotFound) => {}
            Err(err) => return Err(CleanupError::Keystore(err)),
        }
        if adapter.contains(self).map_err(CleanupError::Keystore)? {
            return Err(CleanupError::AliasStillPresent);
        }
        Ok(())
    }
}
