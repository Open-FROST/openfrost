//! Domain labels, hardware messages, transcripts and key derivations (design 24).

#[cfg(test)]
mod tests;

use core::fmt;
use hkdf::Hkdf;
use hpke::kem::{DhP256HkdfSha256, Kem};
use hpke::Serializable;
use ofw_secret::Secret;
use sha2::{Digest, Sha256};
use zeroize::Zeroize;

use crate::entropy::{draw_secret, Draw, Entropy, EntropyError, SECRET_DRAW_LEN};
use crate::format::{ArrayWriter, FactorKind, SLOT_SET_R_LEN, STATIC_HEADER_LEN};
use crate::keys::{
    BindingId, FactorOutput, MasterKey, RecipientPk, Salt, SenderSk, SlotId, SlotSeed, SlotSetKey,
    StateKey, StoreId, KEY_LEN, POINT_LEN,
};
use crate::wipe::Wiped;

/// P-256 KEM private key type from `hpke`.
pub(crate) type KemPrivateKey = <DhP256HkdfSha256 as Kem>::PrivateKey;

/// P-256 KEM public key type from `hpke`.
pub(crate) type KemPublicKey = <DhP256HkdfSha256 as Kem>::PublicKey;

/// Domain label for the message signed by a phone PIN or fingerprint key.
pub(crate) const L_HMAC: &[u8] = b"openfrost/keyslot/v1/hmac";

/// Domain label for the message signed by the phone's chip-binding key.
pub(crate) const L_BIND: &[u8] = b"openfrost/keyslot/v1/bind";

/// Domain label for the phone wrap's HPKE `psk_id`.
pub(crate) const L_PSK: &[u8] = b"openfrost/keyslot/v1/psk-id";

/// Domain label for a slot transcript `T_i`.
pub(crate) const L_SLOT: &[u8] = b"openfrost/keyslot/v1/slot";

/// Domain label for a slot seed derived from its factor outputs.
pub(crate) const L_SEED: &[u8] = b"openfrost/keyslot/v1/seed";

/// Domain label for HPKE `info` on every wrap.
pub(crate) const L_WRAP: &[u8] = b"openfrost/keyslot/v1/wrap";

/// Domain label for the slot-set AEAD key.
pub(crate) const L_SET: &[u8] = b"openfrost/keyslot/v1/slot-set";

/// Domain label for the state-directory key.
pub(crate) const L_STATE: &[u8] = b"openfrost/keyslot/v1/state";

/// Single NUL separator appended after every domain label in design 24.
pub(crate) const LABEL_SEP: [u8; 1] = [0x00];

/// Exact byte length of the HMAC message `m` sent to a phone PIN or fingerprint key.
pub const FACTOR_MESSAGE_LEN: usize = 91;

/// Exact byte length of the HMAC message `m_bind` sent to the phone binding key.
pub const BIND_MESSAGE_LEN: usize = 74;

/// Exact byte length of HPKE `psk_id` on the phone.
pub(crate) const PSK_ID_LEN: usize = 60;

/// Exact byte length of a slot transcript `T_i`.
pub(crate) const TRANSCRIPT_LEN: usize = 32;

/// Derived HPKE recipient key pair for one slot, kept in wiping types.
pub(crate) struct SlotKeyPair {
    pub(crate) sk: KemPrivateKey,
    pub(crate) pk: RecipientPk,
}

impl fmt::Debug for SlotKeyPair {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SlotKeyPair(..)")
    }
}

/// Builds the 91-byte HMAC message `m` for a phone PIN or fingerprint key.
pub fn factor_message(
    store_id: StoreId,
    slot_id: SlotId,
    kind: FactorKind,
    salt: Salt,
) -> [u8; FACTOR_MESSAGE_LEN] {
    let mut out = ArrayWriter::new();
    out.put(L_HMAC);
    out.put(&LABEL_SEP);
    out.put(store_id.as_bytes());
    out.put(slot_id.as_bytes());
    out.put_byte(kind.code());
    out.put(salt.as_bytes());
    out.finish()
}

/// Builds the 74-byte HMAC message `m_bind` for the phone's chip-binding key.
pub fn bind_message(
    store_id: StoreId,
    binding_id: BindingId,
    slot_id: SlotId,
) -> [u8; BIND_MESSAGE_LEN] {
    let mut out = ArrayWriter::new();
    out.put(L_BIND);
    out.put(&LABEL_SEP);
    out.put(store_id.as_bytes());
    out.put(binding_id.as_bytes());
    out.put(slot_id.as_bytes());
    out.finish()
}

/// Builds the 60-byte HPKE `psk_id` for a phone wrap.
pub(crate) fn psk_id(binding_id: BindingId, slot_id: SlotId) -> [u8; PSK_ID_LEN] {
    let mut out = ArrayWriter::new();
    out.put(L_PSK);
    out.put(&LABEL_SEP);
    out.put(binding_id.as_bytes());
    out.put(slot_id.as_bytes());
    out.finish()
}

/// Computes `T_i = SHA-256(L_slot || 0x00 || H_s || D_i)`.
pub(crate) fn slot_transcript(
    static_header: &[u8; STATIC_HEADER_LEN],
    description: &[u8],
) -> [u8; TRANSCRIPT_LEN] {
    let mut hasher = Sha256::new();
    hasher.update(L_SLOT);
    hasher.update(LABEL_SEP);
    hasher.update(static_header);
    hasher.update(description);
    hasher.finalize().into()
}

/// Derives the 32-byte `seed_i` from `T_i` and the slot's factor outputs in canonical order.
pub(crate) fn slot_seed(transcript: &[u8; TRANSCRIPT_LEN], outputs: &[FactorOutput]) -> SlotSeed {
    let mut ikm = Secret::with_capacity(outputs.len() * KEY_LEN);
    for output in outputs {
        ikm.push_bytes(output.bytes())
            .expect("fixed IKM buffer fits every factor output");
    }
    let mut seed = SlotSeed::alloc_zeroed();
    hkdf_sha256_into(
        transcript,
        ikm.as_bytes(),
        &[L_SEED, &LABEL_SEP],
        seed.bytes_mut(),
    );
    seed
}

/// Derives a slot's HPKE recipient key pair from `seed_i` through RFC 9180 `DeriveKeyPair`.
#[inline(always)]
pub(crate) fn derive_slot_keypair(seed: &SlotSeed) -> SlotKeyPair {
    let (sk, pk) = DhP256HkdfSha256::derive_keypair(seed.bytes());
    SlotKeyPair {
        sk,
        pk: encode_recipient_pk(pk),
    }
}

/// Derives a slot's HPKE recipient public key from `seed_i`, dropping the private key inside.
pub(crate) fn derive_slot_public_key(seed: &SlotSeed) -> RecipientPk {
    let (sk, pk) = DhP256HkdfSha256::derive_keypair(seed.bytes());
    drop(sk);
    encode_recipient_pk(pk)
}

#[inline(always)]
fn encode_recipient_pk(pk: KemPublicKey) -> RecipientPk {
    let mut pk_guard = Wiped::new("DerivedPk");
    let pk_ref = pk_guard.put(pk);
    let mut recipient = RecipientPk::alloc_zeroed();
    pk_ref.write_exact(recipient.bytes_mut());
    recipient
}

/// Draws 32 bytes from `Draw::SenderKey` and derives the store's HPKE sender key pair.
pub(crate) fn derive_sender_keypair(
    rng: &mut dyn Entropy,
) -> Result<(SenderSk, [u8; POINT_LEN]), EntropyError> {
    let ikm = draw_secret(rng, Draw::SenderKey, SECRET_DRAW_LEN)?;
    let (sk, pk) = DhP256HkdfSha256::derive_keypair(ikm.as_bytes());
    let mut sender_sk = SenderSk::alloc_zeroed();
    sk.write_exact(sender_sk.bytes_mut());
    let mut sender_pk = [0u8; POINT_LEN];
    pk.write_exact(&mut sender_pk);
    Ok((sender_sk, sender_pk))
}

/// Derives the 32-byte state key under `master_key` and `store_id`.
pub(crate) fn derive_state_key(store_id: StoreId, master_key: &MasterKey) -> StateKey {
    let mut key = StateKey::alloc_zeroed();
    hkdf_sha256_into(
        store_id.as_bytes(),
        master_key.bytes(),
        &[L_STATE, &LABEL_SEP],
        key.bytes_mut(),
    );
    key
}

/// Derives the 32-byte slot-set AEAD key under `master_key`, `r` and `store_id`.
pub(crate) fn derive_slot_set_key(
    r: &[u8; SLOT_SET_R_LEN],
    store_id: StoreId,
    master_key: &MasterKey,
) -> SlotSetKey {
    let mut key = SlotSetKey::alloc_zeroed();
    hkdf_sha256_into(
        r,
        master_key.bytes(),
        &[L_SET, &LABEL_SEP, store_id.as_bytes()],
        key.bytes_mut(),
    );
    key
}

/// Runs HKDF-SHA256 while keeping the `Hkdf` state in a wiping guard and zeroing the PRK.
fn hkdf_sha256_into(salt: &[u8], ikm: &[u8], info: &[&[u8]], out: &mut [u8]) {
    let mut guard = Wiped::new("Hkdf");
    let (mut prk, hk) = Hkdf::<Sha256>::extract(Some(salt), ikm);
    prk.zeroize();
    let hk = guard.put(hk);
    hk.expand_multi_info(info, out)
        .expect("output length fits within HKDF-SHA256 bounds");
}
