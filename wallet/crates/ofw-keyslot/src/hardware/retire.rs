//! Keep the authenticated public identities across state adoption. Never sweep wallet keys.

use super::{EnclaveKey, FactorId};
use crate::{
    ChangeCause, ChangeError, CleanupError, FactorParams, KeyError, Keyring, Keystore, SlotId,
    Store,
};

#[derive(Default)]
pub(crate) struct Retired {
    pub(crate) item: Option<crate::keychain::ItemId>,
    enclave: Vec<EnclaveKey>,
}

impl Retired {
    pub(crate) fn collect(
        store: &Store,
        keys: &mut dyn Keystore,
        exclude: Option<SlotId>,
    ) -> Result<Self, ChangeError> {
        let (kr, mut retired) = (store.keyring(), Self::default());
        #[cfg(feature = "mac-signer")]
        if store.platform() == crate::Platform::MacSigner {
            // The pinned identity still retires a key that the adapter no longer finds.
            let key = store.binding_key().enclave_key();
            let key = key.map_err(|e| ChangeError::NotCommitted(ChangeCause::Keystore(e)))?;
            retired.enclave.push(key);
        }
        if let Some(id) = exclude {
            retired.slot(kr, id);
        }
        if (retired.item.is_some() && keys.keychain().is_none())
            || (!retired.enclave.is_empty() && keys.enclave().is_none())
        {
            return Err(ChangeError::NotCommitted(ChangeCause::Keystore(
                KeyError::Unavailable,
            )));
        }
        Ok(retired)
    }

    fn slot(&mut self, kr: &Keyring, id: SlotId) {
        self.item = crate::keychain::removed_item(kr, id);
        let slot = kr
            .slots()
            .iter()
            .find(|s| s.id == id)
            .expect("checked slot");
        for entry in &slot.entries {
            if let FactorParams::TouchId { enclave_pk } = entry.params {
                let tag = FactorId::new(kr.header(), id, entry.salt).touch_id_tag();
                self.enclave.push(EnclaveKey {
                    tag,
                    pk: enclave_pk,
                });
            }
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.item.is_none() && self.enclave.is_empty()
    }

    pub(crate) fn pending_entries(&self) -> Vec<crate::PendingEntry> {
        self.enclave
            .iter()
            .map(|key| crate::PendingEntry::retiring(key.tag.clone(), key.pk))
            .collect()
    }

    pub(crate) fn delete_keychain(&mut self, keys: &mut dyn Keystore) -> Result<(), CleanupError> {
        if let Some((id, slot, salt)) = self.item {
            crate::keychain_names(id, slot, salt).delete_verified(keys)?;
            self.item = None;
        }
        Ok(())
    }
}
