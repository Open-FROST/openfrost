//! Plaintext parsing and post-decryption verification for the slot set.

use hpke::kem::{DhP256HkdfSha256, Kem};
use hpke::{Deserializable, Serializable};

use super::{OpenedSlotSet, SlotSetEntry, SlotSetError};
use crate::derive::{slot_transcript, KemPrivateKey, KemPublicKey, TRANSCRIPT_LEN};
use crate::format::{expected_slot_set_plaintext_len, Header, Keyring, FORMAT_VERSION};
use crate::keys::{BindingId, RecipientPk, SenderSk, SlotId, ID_LEN, KEY_LEN, POINT_LEN};
use crate::wipe::Wiped;

/// Leading SEC1 byte for uncompressed P-256 points.
const UNCOMPRESSED_POINT_PREFIX: u8 = 0x04;

pub(super) fn parse_and_verify(
    keyring: &Keyring,
    plaintext: &[u8],
    opened_slot: Option<(SlotId, &RecipientPk)>,
) -> Result<OpenedSlotSet, SlotSetError> {
    let header = keyring.header();
    if plaintext.len() != expected_slot_set_plaintext_len(keyring.slots().len()) {
        return Err(SlotSetError::BadLength);
    }
    let (sender_sk, rest) = parse_prefix(header, plaintext)?;
    let slots = parse_entries(keyring, rest)?;
    if let Some((opened_id, derived_pk)) = opened_slot {
        verify_opened_slot(&slots, opened_id, derived_pk)?;
    }
    Ok(OpenedSlotSet { sender_sk, slots })
}

fn parse_prefix<'a>(
    header: &Header,
    plaintext: &'a [u8],
) -> Result<(SenderSk, &'a [u8]), SlotSetError> {
    let (format_byte, rest) = take(plaintext, 1)?;
    if format_byte[0] != FORMAT_VERSION {
        return Err(SlotSetError::BadFormat);
    }
    let (gen_bytes, rest) = take(rest, 8)?;
    if u64::from_le_bytes(gen_bytes.try_into().expect("8")) != header.generation {
        return Err(SlotSetError::GenerationMismatch);
    }
    let (state_bytes, rest) = take(rest, 8)?;
    if u64::from_le_bytes(state_bytes.try_into().expect("8")) != header.state_gen {
        return Err(SlotSetError::StateGenMismatch);
    }
    let (bind_bytes, rest) = take(rest, ID_LEN)?;
    if BindingId::new(bind_bytes.try_into().expect("16")) != header.binding_id {
        return Err(SlotSetError::BindingIdMismatch);
    }
    let (sk_bytes, rest) = take(rest, KEY_LEN)?;
    let sender_sk = verify_sender_sk(sk_bytes, &header.sender_pk)?;
    let (count_byte, rest) = take(rest, 1)?;
    if count_byte[0] != header.slot_count {
        return Err(SlotSetError::SlotCountMismatch);
    }
    Ok((sender_sk, rest))
}

fn verify_sender_sk(
    sk_bytes: &[u8],
    expected_pk: &[u8; POINT_LEN],
) -> Result<SenderSk, SlotSetError> {
    let mut sender_sk = SenderSk::alloc_zeroed();
    sender_sk.bytes_mut().copy_from_slice(sk_bytes);
    let sk = KemPrivateKey::from_bytes(sender_sk.bytes())
        .map_err(|_| SlotSetError::SenderKeyMismatch)?;
    let derived = DhP256HkdfSha256::sk_to_pk(&sk);
    let mut derived_bytes = [0u8; POINT_LEN];
    derived.write_exact(&mut derived_bytes);
    if &derived_bytes != expected_pk {
        return Err(SlotSetError::SenderKeyMismatch);
    }
    Ok(sender_sk)
}

fn parse_entries(keyring: &Keyring, mut rest: &[u8]) -> Result<Vec<SlotSetEntry>, SlotSetError> {
    let static_header = keyring.header().static_bytes();
    let mut entries = Vec::with_capacity(keyring.slots().len());
    for record in keyring.slots() {
        let (id_bytes, next) = take(rest, ID_LEN)?;
        let slot_id = SlotId::new(id_bytes.try_into().expect("16"));
        if slot_id != record.id {
            return Err(SlotSetError::SlotIdMismatch);
        }
        let (t_bytes, next) = take(next, TRANSCRIPT_LEN)?;
        let expected_t = slot_transcript(&static_header, &record.description());
        if t_bytes != expected_t {
            return Err(SlotSetError::TranscriptMismatch);
        }
        let (pk_bytes, next) = take(next, POINT_LEN)?;
        let recipient_pk = verify_recipient_pk(pk_bytes)?;
        entries.push(SlotSetEntry {
            slot_id,
            transcript: expected_t,
            recipient_pk,
        });
        rest = next;
    }
    if !rest.is_empty() {
        return Err(SlotSetError::BadLength);
    }
    Ok(entries)
}

fn verify_recipient_pk(pk_bytes: &[u8]) -> Result<RecipientPk, SlotSetError> {
    let mut pk = RecipientPk::alloc_zeroed();
    pk.bytes_mut().copy_from_slice(pk_bytes);
    if pk.bytes()[0] != UNCOMPRESSED_POINT_PREFIX {
        return Err(SlotSetError::InvalidRecipientKey);
    }
    let mut guard = Wiped::new("SlotSetRecipientPk");
    let _ = guard
        .put(KemPublicKey::from_bytes(pk.bytes()).map_err(|_| SlotSetError::InvalidRecipientKey)?);
    Ok(pk)
}

fn verify_opened_slot(
    entries: &[SlotSetEntry],
    opened_id: SlotId,
    derived_pk: &RecipientPk,
) -> Result<(), SlotSetError> {
    let entry = entries
        .iter()
        .find(|e| e.slot_id == opened_id)
        .ok_or(SlotSetError::SlotIdMismatch)?;
    if !bool::from(entry.recipient_pk.ct_eq(derived_pk)) {
        return Err(SlotSetError::DerivedKeyMismatch);
    }
    Ok(())
}

fn take(slice: &[u8], len: usize) -> Result<(&[u8], &[u8]), SlotSetError> {
    slice.split_at_checked(len).ok_or(SlotSetError::BadLength)
}
