//! Only signer keyrings use a hardware answer as an HPKE PSK.

use crate::{
    bind_message, binding_alias, keystore_calls::answer_checked, BindingAnswer, BindingId,
    KeyError, Keystore, Platform, SlotId, StoreId,
};

pub(crate) fn answer(
    keys: &mut dyn Keystore,
    platform: Platform,
    store: StoreId,
    binding: BindingId,
    slot: SlotId,
    fill: u8,
) -> Result<BindingAnswer, KeyError> {
    let mut answer = BindingAnswer::zeroed();
    let out = answer.as_mut_bytes();
    match platform {
        Platform::Desktop => return Err(KeyError::Unavailable),
        Platform::Phone => {
            let msg = bind_message(store, binding, slot);
            answer_checked(keys, &binding_alias(binding), &msg, out, fill)?;
        }
        #[cfg(feature = "mac-signer")]
        Platform::MacSigner => {
            let key = mac_key(keys, binding)?;
            let input: &[&[u8]] = &[store.as_bytes(), binding.as_bytes(), slot.as_bytes()];
            let peer = super::enclave::peer(input, L_BIND_PEER)?;
            key.agree(keys, &peer, out, fill)?;
        }
    }
    Ok(answer)
}

#[cfg(feature = "mac-signer")]
const L_BIND_PEER: &[u8] = b"openfrost/keyslot/v1/bind-peer";

#[cfg(feature = "mac-signer")]
pub(crate) fn mac_tag(id: BindingId) -> String {
    format!("org.openfrost.signer.bind.{}", id.to_hex())
}

#[cfg(feature = "mac-signer")]
pub(super) fn mac_key(
    keys: &mut dyn Keystore,
    id: BindingId,
) -> Result<super::EnclaveKey, KeyError> {
    let tag = mac_tag(id);
    let pk = keys
        .enclave()
        .ok_or(KeyError::Unavailable)?
        .public_key(&tag)?;
    p256::PublicKey::from_sec1_bytes(&pk).map_err(|_| KeyError::Voided)?;
    Ok(super::EnclaveKey { tag, pk })
}

#[cfg(feature = "mac-signer")]
pub(crate) fn create_mac(
    env: &mut crate::Env<'_>,
    store_id: StoreId,
    origin: crate::PendingOrigin,
    id: BindingId,
    created: &mut crate::commit::Created,
) -> Result<BindingId, crate::ChangeCause> {
    if id.is_zero() {
        return Err(crate::ChangeCause::Entropy(crate::EntropyError));
    }
    super::EnclaveKey::create(
        env,
        Platform::MacSigner,
        store_id,
        origin,
        mac_tag(id),
        crate::EnclaveRole::Binding,
        created,
    )?;
    Ok(id)
}
