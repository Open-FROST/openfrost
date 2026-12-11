//! Sealed slot set holding the sender private key and every slot's recipient public key.

#[cfg(test)]
mod tests;
mod verify;

use chacha20poly1305::{AeadInPlace, ChaCha20Poly1305, Key, KeyInit, Nonce, Tag};
use core::fmt;
use ofw_secret::Secret;

use crate::derive::{derive_slot_set_key, TRANSCRIPT_LEN};
use crate::entropy::{draw_array, Draw, Entropy, EntropyError};
use crate::format::{
    expected_sealed_slot_set_len, expected_slot_set_plaintext_len, Header, Keyring, FORMAT_VERSION,
    HEADER_LEN, MAX_SLOTS, SLOT_SET_R_LEN, SLOT_SET_TAG_LEN,
};
use crate::keys::{MasterKey, RecipientPk, SenderSk, SlotId, StoreId};

/// Maximum plaintext byte length of a slot set (16 slots: `66 + 113 * 16 = 1,874`).
pub(crate) const MAX_SLOT_SET_PLAINTEXT_LEN: usize = expected_slot_set_plaintext_len(MAX_SLOTS);

/// Fixed 12-byte zero nonce used because each seal derives a fresh key from a random `r`.
const ZERO_NONCE: [u8; 12] = [0u8; 12];

/// Authenticated entry for one slot inside an opened slot set.
pub(crate) struct SlotSetEntry {
    pub(crate) slot_id: SlotId,
    pub(crate) transcript: [u8; TRANSCRIPT_LEN],
    pub(crate) recipient_pk: RecipientPk,
}

impl fmt::Debug for SlotSetEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SlotSetEntry(..)")
    }
}

/// Decrypted and verified contents of a keyring's sealed slot set.
pub(crate) struct OpenedSlotSet {
    pub(crate) sender_sk: SenderSk,
    pub(crate) slots: Vec<SlotSetEntry>,
}

impl fmt::Debug for OpenedSlotSet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("OpenedSlotSet(..)")
    }
}

/// Failure when opening or verifying the sealed slot set after opening a slot's wrap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlotSetError {
    /// Sealed slot-set length does not match the keyring's slot count.
    BadLength,
    /// Authenticated decryption of the sealed slot set failed.
    DecryptFailed,
    /// Plaintext slot-set format byte is not 1.
    BadFormat,
    /// Plaintext `generation` does not equal the header's `generation`.
    GenerationMismatch,
    /// Plaintext `state_gen` does not equal the header's `state_gen`.
    StateGenMismatch,
    /// Plaintext `binding_id` does not equal the header's `binding_id`.
    BindingIdMismatch,
    /// Plaintext `sender_sk` does not match the header's `sender_pk`.
    SenderKeyMismatch,
    /// Plaintext `slot_count` does not equal the header's `slot_count`.
    SlotCountMismatch,
    /// Plaintext slot ids do not match the keyring's slot records in order.
    SlotIdMismatch,
    /// Plaintext slot transcript `T_i` does not match the keyring's slot description.
    TranscriptMismatch,
    /// A plaintext `recipient_pk` is not a valid uncompressed P-256 curve point.
    InvalidRecipientKey,
    /// The opening slot's derived public key does not equal its `recipient_pk`.
    DerivedKeyMismatch,
}

impl fmt::Display for SlotSetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            SlotSetError::BadLength => "the sealed slot set has an invalid length",
            SlotSetError::DecryptFailed => "the sealed slot set failed authentication",
            SlotSetError::BadFormat => "the slot set format byte is unsupported",
            SlotSetError::GenerationMismatch => {
                "the slot set generation does not match the keyring header"
            }
            SlotSetError::StateGenMismatch => {
                "the slot set state_gen does not match the keyring header"
            }
            SlotSetError::BindingIdMismatch => {
                "the slot set binding_id does not match the keyring header"
            }
            SlotSetError::SenderKeyMismatch => {
                "the slot set sender key does not match the keyring header"
            }
            SlotSetError::SlotCountMismatch => {
                "the slot set slot_count does not match the keyring header"
            }
            SlotSetError::SlotIdMismatch => {
                "the slot set slot ids do not match the keyring records"
            }
            SlotSetError::TranscriptMismatch => {
                "the slot set transcript does not match the keyring record"
            }
            SlotSetError::InvalidRecipientKey => {
                "the slot set holds an invalid recipient public key"
            }
            SlotSetError::DerivedKeyMismatch => {
                "the derived slot public key does not match the slot set"
            }
        })
    }
}

impl std::error::Error for SlotSetError {}

/// Seals `slot_set` for `header` under `master_key`, drawing a fresh 32-byte `r`.
pub(crate) fn seal_slot_set(
    header: &Header,
    slot_set: &OpenedSlotSet,
    master_key: &MasterKey,
    rng: &mut dyn Entropy,
) -> Result<Vec<u8>, EntropyError> {
    let mut pt = encode_plaintext(header, slot_set);
    let header_bytes = header.bytes();
    seal_secret_buffer(master_key, header.store_id, &header_bytes, &mut pt, rng)
}

/// Seals exact slot-set plaintext bytes under `master_key`, drawing a fresh 32-byte `r`.
#[cfg(test)]
pub(crate) fn seal_slot_set_plaintext(
    master_key: &MasterKey,
    store_id: StoreId,
    header_bytes: &[u8; HEADER_LEN],
    plaintext: &[u8],
    rng: &mut dyn Entropy,
) -> Result<Vec<u8>, EntropyError> {
    let mut pt = Secret::with_capacity(MAX_SLOT_SET_PLAINTEXT_LEN);
    pt.push_bytes(plaintext)
        .expect("slot-set plaintext fits within fixed 1,874-byte buffer");
    seal_secret_buffer(master_key, store_id, header_bytes, &mut pt, rng)
}

fn encode_plaintext(header: &Header, slot_set: &OpenedSlotSet) -> Secret {
    let mut pt = Secret::with_capacity(MAX_SLOT_SET_PLAINTEXT_LEN);
    pt.push(FORMAT_VERSION).expect("format fits");
    pt.push_bytes(&header.generation.to_le_bytes())
        .expect("gen fits");
    pt.push_bytes(&header.state_gen.to_le_bytes())
        .expect("state_gen fits");
    pt.push_bytes(header.binding_id.as_bytes())
        .expect("binding_id fits");
    pt.push_bytes(slot_set.sender_sk.bytes())
        .expect("sender_sk fits");
    pt.push(header.slot_count).expect("slot_count fits");
    for entry in &slot_set.slots {
        pt.push_bytes(entry.slot_id.as_bytes())
            .expect("slot_id fits");
        pt.push_bytes(&entry.transcript).expect("transcript fits");
        pt.push_bytes(entry.recipient_pk.bytes())
            .expect("recipient_pk fits");
    }
    pt
}

fn seal_secret_buffer(
    master_key: &MasterKey,
    store_id: StoreId,
    header_bytes: &[u8; HEADER_LEN],
    buf: &mut Secret,
    rng: &mut dyn Entropy,
) -> Result<Vec<u8>, EntropyError> {
    let r: [u8; SLOT_SET_R_LEN] = draw_array(rng, Draw::SlotSetR)?;
    let key = derive_slot_set_key(&r, store_id, master_key);
    let cipher = ChaCha20Poly1305::new(Key::from_slice(key.bytes()));
    let tag = cipher
        .encrypt_in_place_detached(
            Nonce::from_slice(&ZERO_NONCE),
            header_bytes,
            buf.as_mut_bytes(),
        )
        .expect("slot-set buffer length fits ChaCha20-Poly1305");
    drop(cipher);
    drop(key);
    let mut out = Vec::with_capacity(SLOT_SET_R_LEN + buf.len() + SLOT_SET_TAG_LEN);
    out.extend_from_slice(&r);
    out.extend_from_slice(buf.as_bytes());
    out.extend_from_slice(tag.as_slice());
    Ok(out)
}

/// Decrypts and runs every design 24 verification check on `keyring`'s sealed slot set.
pub(crate) fn open_slot_set(
    keyring: &Keyring,
    master_key: &MasterKey,
    opened_slot: Option<(SlotId, &RecipientPk)>,
) -> Result<OpenedSlotSet, SlotSetError> {
    let sealed = keyring.sealed_slot_set();
    let expected = expected_sealed_slot_set_len(keyring.slots().len());
    if sealed.len() != expected {
        return Err(SlotSetError::BadLength);
    }
    let pt = decrypt_slot_set(keyring.header(), sealed, master_key)?;
    verify::parse_and_verify(keyring, pt.as_bytes(), opened_slot)
}

fn decrypt_slot_set(
    header: &Header,
    sealed: &[u8],
    master_key: &MasterKey,
) -> Result<Secret, SlotSetError> {
    let (r_slice, rest) = sealed.split_at(SLOT_SET_R_LEN);
    let (ct, tag_slice) = rest.split_at(rest.len() - SLOT_SET_TAG_LEN);
    let r: [u8; SLOT_SET_R_LEN] = r_slice.try_into().expect("32-byte r");
    let key = derive_slot_set_key(&r, header.store_id, master_key);
    let mut pt = Secret::with_capacity(MAX_SLOT_SET_PLAINTEXT_LEN);
    pt.push_bytes(ct).map_err(|_| SlotSetError::BadLength)?;
    let cipher = ChaCha20Poly1305::new(Key::from_slice(key.bytes()));
    cipher
        .decrypt_in_place_detached(
            Nonce::from_slice(&ZERO_NONCE),
            &header.bytes(),
            pt.as_mut_bytes(),
            Tag::from_slice(tag_slice),
        )
        .map_err(|_| SlotSetError::DecryptFailed)?;
    drop(cipher);
    drop(key);
    Ok(pt)
}
