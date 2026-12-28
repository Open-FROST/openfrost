//! Only signer keyrings use a hardware answer as an HPKE PSK.

#[cfg(feature = "mac-signer")]
use super::enclave::Point;
use crate::{
    bind_message, binding_alias, keystore_calls::answer_checked, BindingAnswer, BindingId,
    KeyError, Keystore, Platform, SlotId, StoreId,
};

/// The chip binding key of one keyring.
///
/// On the Mac signer the first answer pins the public key, and `create` pins the key it made. Every
/// later answer must come from the pinned key, so a swapped key can't slip into a change.
#[derive(Clone, Copy)]
pub(crate) struct BindingKey {
    pub(crate) id: BindingId,
    #[cfg(feature = "mac-signer")]
    pub(super) pk: Option<Point>,
}

impl BindingKey {
    pub(crate) fn unpinned(id: BindingId) -> Self {
        Self {
            id,
            #[cfg(feature = "mac-signer")]
            pk: None,
        }
    }

    /// Asks the chip for the binding answer of `slot`.
    pub(crate) fn answer(
        &mut self,
        keys: &mut dyn Keystore,
        platform: Platform,
        store: StoreId,
        slot: SlotId,
        fill: u8,
    ) -> Result<BindingAnswer, KeyError> {
        let mut answer = BindingAnswer::zeroed();
        let out = answer.as_mut_bytes();
        match platform {
            Platform::Desktop => return Err(KeyError::Unavailable),
            Platform::Phone => {
                let msg = bind_message(store, self.id, slot);
                answer_checked(keys, &binding_alias(self.id), &msg, out, fill)?;
            }
            #[cfg(feature = "mac-signer")]
            Platform::MacSigner => {
                let input: &[&[u8]] = &[store.as_bytes(), self.id.as_bytes(), slot.as_bytes()];
                let peer = super::enclave::peer(input, L_BIND_PEER)?;
                let tag = mac_tag(self.id);
                self.pk = Some(super::enclave::agree(
                    keys, &tag, self.pk, &peer, out, fill,
                )?);
            }
        }
        Ok(answer)
    }

    /// The pinned key under its Enclave tag, for its retirement.
    #[cfg(feature = "mac-signer")]
    pub(super) fn enclave_key(self) -> Result<super::EnclaveKey, KeyError> {
        let pk = self.pk.ok_or(KeyError::Unavailable)?;
        let tag = mac_tag(self.id);
        Ok(super::EnclaveKey { tag, pk })
    }
}

#[cfg(feature = "mac-signer")]
const L_BIND_PEER: &[u8] = b"openfrost/keyslot/v1/bind-peer";

#[cfg(feature = "mac-signer")]
pub(crate) fn mac_tag(id: BindingId) -> String {
    format!("org.openfrost.signer.bind.{}", id.to_hex())
}

#[cfg(feature = "mac-signer")]
pub(crate) fn create_mac(
    env: &mut crate::Env<'_>,
    store_id: StoreId,
    origin: crate::PendingOrigin,
    id: BindingId,
    created: &mut crate::commit::Created,
) -> Result<BindingKey, crate::ChangeCause> {
    if id.is_zero() {
        return Err(crate::ChangeCause::Entropy(crate::EntropyError));
    }
    let (tag, role) = (mac_tag(id), crate::EnclaveRole::Binding);
    let platform = Platform::MacSigner;
    let pk = super::EnclaveKey::create(env, platform, store_id, origin, tag, role, created)?;
    Ok(BindingKey { id, pk: Some(pk) })
}
