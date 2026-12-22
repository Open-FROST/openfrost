//! Keep the authenticated public identities across state adoption. Never sweep wallet keys.

use super::{EnclaveKey, FactorId};
use crate::{
    ChangeCause, ChangeError, CleanupError, FactorParams, KeyError, Keyring, Keystore, SlotId,
};

#[derive(Default)]
pub(crate) struct Retired {
    pub(crate) item: Option<crate::keychain::ItemId>,
    enclave: Vec<EnclaveKey>,
}

impl Retired {
    pub(crate) fn collect(
        kr: &Keyring,
        keys: &mut dyn Keystore,
        exclude: Option<SlotId>,
    ) -> Result<Self, ChangeError> {
        let mut retired = Self::default();
        #[cfg(feature = "mac-signer")]
        if kr.header().platform == crate::Platform::MacSigner {
            let key = super::binding::mac_key(keys, kr.header().binding_id)
                .map_err(|e| ChangeError::NotCommitted(ChangeCause::Keystore(e)))?;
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

    pub(crate) fn delete(&mut self, keys: &mut dyn Keystore) -> Result<(), CleanupError> {
        let mut result = Ok(());
        for key in &self.enclave {
            result = result.and(key.delete_verified(keys));
        }
        if let Some((id, slot, salt)) = self.item {
            let deleted = crate::keychain_names(id, slot, salt).delete_verified(keys);
            if deleted.is_ok() {
                self.item = None;
            }
            result = result.and(deleted);
        }
        result
    }
}
