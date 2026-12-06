use hpke::kem::{DhP256HkdfSha256, Kem};
use hpke::Serializable;

use super::{
    open_slot_set, seal_slot_set, seal_slot_set_plaintext, OpenedSlotSet, SlotSetEntry,
    SlotSetError,
};
use crate::derive::{derive_sender_keypair, derive_slot_keypair, slot_transcript};
use crate::entropy::{Draw, EntropyError};
use crate::fakes::ScriptedEntropy;
use crate::format::{
    expected_slot_set_plaintext_len, FactorEntry, FactorKind, FactorParams, Header, Keyring,
    Platform, SlotRecord, FORMAT_VERSION, WRAP_CT_LEN,
};
use crate::keys::{
    BindingId, MasterKey, RecipientPk, Salt, SenderSk, SlotId, SlotSeed, StoreId, POINT_LEN,
};
use crate::wipe::test_hooks;

struct Fixture {
    header: Header,
    slots: Vec<SlotRecord>,
    sender_sk: SenderSk,
    mk: MasterKey,
    pk1: RecipientPk,
    pk2: RecipientPk,
}

fn dummy_slot(id: u8, kind: FactorKind, salt: u8, enc_seed: u8, ct_fill: u8) -> SlotRecord {
    let (_, enc_pk) = DhP256HkdfSha256::derive_keypair(&[enc_seed; 32]);
    let mut enc = [0u8; POINT_LEN];
    enc_pk.write_exact(&mut enc);
    SlotRecord {
        id: SlotId::new([id; 16]),
        entries: vec![FactorEntry {
            kind,
            salt: Salt::new([salt; 32]),
            params: FactorParams::None,
        }],
        enc,
        ct: [ct_fill; WRAP_CT_LEN],
    }
}

fn recipient_from_fill(fill: u8) -> RecipientPk {
    let mut seed = SlotSeed::alloc_zeroed();
    seed.bytes_mut().fill(fill);
    derive_slot_keypair(&seed).pk
}

fn build_fixture(rng: &mut ScriptedEntropy) -> Fixture {
    let (sender_sk, sender_pk) = derive_sender_keypair(rng).expect("sender");
    let header = Header {
        platform: Platform::Phone,
        store_id: StoreId::new([0x11; 16]),
        sender_pk,
        generation: 2,
        state_gen: 1,
        binding_id: BindingId::new([0x22; 16]),
        slot_count: 2,
    };
    let mut mk = MasterKey::alloc_zeroed();
    mk.bytes_mut().fill(0x77);
    Fixture {
        header,
        slots: vec![
            dummy_slot(0x10, FactorKind::PhonePin, 0x01, 0x41, 0xaa),
            dummy_slot(0x20, FactorKind::Fingerprint, 0x02, 0x42, 0xbb),
        ],
        sender_sk,
        mk,
        pk1: recipient_from_fill(0x31),
        pk2: recipient_from_fill(0x32),
    }
}

fn clone_recipient(pk: &RecipientPk) -> RecipientPk {
    let mut out = RecipientPk::alloc_zeroed();
    out.bytes_mut().copy_from_slice(pk.bytes());
    out
}

fn clone_sender(sk: &SenderSk) -> SenderSk {
    let mut out = SenderSk::alloc_zeroed();
    out.bytes_mut().copy_from_slice(sk.bytes());
    out
}

fn fixture_slot_set(f: &Fixture) -> OpenedSlotSet {
    let hs = f.header.static_bytes();
    OpenedSlotSet {
        sender_sk: clone_sender(&f.sender_sk),
        slots: vec![
            SlotSetEntry {
                slot_id: f.slots[0].id,
                transcript: slot_transcript(&hs, &f.slots[0].description()),
                recipient_pk: clone_recipient(&f.pk1),
            },
            SlotSetEntry {
                slot_id: f.slots[1].id,
                transcript: slot_transcript(&hs, &f.slots[1].description()),
                recipient_pk: clone_recipient(&f.pk2),
            },
        ],
    }
}

fn raw_plaintext(f: &Fixture) -> Vec<u8> {
    let hs = f.header.static_bytes();
    let mut pt = Vec::with_capacity(expected_slot_set_plaintext_len(2));
    pt.push(FORMAT_VERSION);
    pt.extend_from_slice(&f.header.generation.to_le_bytes());
    pt.extend_from_slice(&f.header.state_gen.to_le_bytes());
    pt.extend_from_slice(f.header.binding_id.as_bytes());
    pt.extend_from_slice(f.sender_sk.bytes());
    pt.push(f.header.slot_count);
    for (slot, pk) in f.slots.iter().zip([&f.pk1, &f.pk2]) {
        pt.extend_from_slice(slot.id.as_bytes());
        pt.extend_from_slice(&slot_transcript(&hs, &slot.description()));
        pt.extend_from_slice(pk.bytes());
    }
    pt
}

fn seal_pt(f: &Fixture, pt: &[u8], rng: &mut ScriptedEntropy) -> Keyring {
    let hbytes = f.header.bytes();
    let sealed = seal_slot_set_plaintext(&f.mk, f.header.store_id, &hbytes, pt, rng)
        .expect("seal tampered pt");
    Keyring::from_parts(f.header.clone(), f.slots.clone(), sealed)
}

#[test]
fn seal_and_open_round_trips_hides_debug_and_wipes_decoded_pks() {
    let mut rng = ScriptedEntropy::new();
    let f = build_fixture(&mut rng);
    let set = fixture_slot_set(&f);
    assert_eq!(format!("{set:?}"), "OpenedSlotSet(..)");
    assert_eq!(format!("{:?}", set.slots[0]), "SlotSetEntry(..)");

    let sealed = seal_slot_set(&f.header, &set, &f.mk, &mut rng).expect("seal");
    assert_eq!(rng.log().last(), Some(&(Draw::SlotSetR, 32)));
    let kr = Keyring::from_parts(f.header.clone(), f.slots.clone(), sealed);
    test_hooks::clear();
    let mut opened = open_slot_set(&kr, &f.mk, Some((f.slots[0].id, &f.pk1))).expect("open");
    let wiped = test_hooks::take()
        .into_iter()
        .filter(|e| e.kind == "SlotSetRecipientPk" && e.all_zero)
        .count();
    assert!(wiped >= 2);
    assert_eq!(opened.sender_sk.bytes(), f.sender_sk.bytes());
    assert!(bool::from(opened.slots[0].recipient_pk.ct_eq(&f.pk1)));
    assert!(bool::from(opened.slots[1].recipient_pk.ct_eq(&f.pk2)));

    let (sk_h, pk_h) = (
        opened.sender_sk.record_on_drop(),
        opened.slots[0].recipient_pk.record_on_drop(),
    );
    drop(opened);
    assert_eq!(sk_h.lock().unwrap().take().unwrap().bytes, vec![0; 32]);
    assert_eq!(pk_h.lock().unwrap().take().unwrap().bytes, vec![0; 65]);
}

#[test]
fn seal_slot_set_fails_on_entropy_error() {
    let mut rng = ScriptedEntropy::new();
    let f = build_fixture(&mut rng);
    let set = fixture_slot_set(&f);
    rng.fail_next();
    assert_eq!(
        seal_slot_set(&f.header, &set, &f.mk, &mut rng).unwrap_err(),
        EntropyError
    );
}

fn assert_tampered_err(
    f: &Fixture,
    base: &[u8],
    rng: &mut ScriptedEntropy,
    mutate: impl FnOnce(&mut [u8]),
    want: SlotSetError,
) {
    let mut pt = base.to_vec();
    mutate(&mut pt);
    assert_eq!(
        open_slot_set(&seal_pt(f, &pt, rng), &f.mk, None).unwrap_err(),
        want
    );
}

#[test]
fn open_rejects_wrong_key_and_derived_key_mismatch() {
    let mut rng = ScriptedEntropy::new();
    let f = build_fixture(&mut rng);
    let good_kr = seal_pt(&f, &raw_plaintext(&f), &mut rng);

    let mut wrong_mk = MasterKey::alloc_zeroed();
    wrong_mk.bytes_mut().fill(0x78);
    assert_eq!(
        open_slot_set(&good_kr, &wrong_mk, None).unwrap_err(),
        SlotSetError::DecryptFailed
    );
    let bad_pk = open_slot_set(&good_kr, &f.mk, Some((f.slots[0].id, &f.pk2))).unwrap_err();
    assert_eq!(bad_pk, SlotSetError::DerivedKeyMismatch);
}

#[test]
fn open_rejects_tampered_format_and_generations() {
    let mut rng = ScriptedEntropy::new();
    let f = build_fixture(&mut rng);
    let b = raw_plaintext(&f);
    assert_tampered_err(&f, &b, &mut rng, |pt| pt[0] = 2, SlotSetError::BadFormat);
    assert_tampered_err(
        &f,
        &b,
        &mut rng,
        |pt| pt[1..9].copy_from_slice(&99u64.to_le_bytes()),
        SlotSetError::GenerationMismatch,
    );
    assert_tampered_err(
        &f,
        &b,
        &mut rng,
        |pt| pt[9..17].copy_from_slice(&2u64.to_le_bytes()),
        SlotSetError::StateGenMismatch,
    );
}

#[test]
fn open_rejects_tampered_binding_sender_and_count() {
    let mut rng = ScriptedEntropy::new();
    let f = build_fixture(&mut rng);
    let b = raw_plaintext(&f);
    assert_tampered_err(
        &f,
        &b,
        &mut rng,
        |pt| pt[17] ^= 1,
        SlotSetError::BindingIdMismatch,
    );
    assert_tampered_err(
        &f,
        &b,
        &mut rng,
        |pt| pt[33] ^= 1,
        SlotSetError::SenderKeyMismatch,
    );
    assert_tampered_err(
        &f,
        &b,
        &mut rng,
        |pt| pt[65] = 1,
        SlotSetError::SlotCountMismatch,
    );
}

#[test]
fn open_rejects_tampered_slot_entries() {
    let mut rng = ScriptedEntropy::new();
    let f = build_fixture(&mut rng);
    let base_pt = raw_plaintext(&f);
    let swap = |pt: &mut [u8]| {
        pt[66..179].copy_from_slice(&base_pt[179..292]);
        pt[179..292].copy_from_slice(&base_pt[66..179]);
    };
    assert_tampered_err(&f, &base_pt, &mut rng, swap, SlotSetError::SlotIdMismatch);
    assert_tampered_err(
        &f,
        &base_pt,
        &mut rng,
        |pt| pt[66 + 16] ^= 1,
        SlotSetError::TranscriptMismatch,
    );
    assert_tampered_err(
        &f,
        &base_pt,
        &mut rng,
        |pt| pt[66 + 48..66 + 113].fill(0x04),
        SlotSetError::InvalidRecipientKey,
    );
}

#[test]
fn open_slot_set_drops_slot_set_key_before_verifying_entries() {
    let mut rng = ScriptedEntropy::new();
    let f = build_fixture(&mut rng);
    let kr = seal_pt(&f, &raw_plaintext(&f), &mut rng);
    test_hooks::clear();
    let _ = open_slot_set(&kr, &f.mk, Some((f.slots[0].id, &f.pk1))).expect("open");
    let kinds: Vec<&str> = test_hooks::take().into_iter().map(|e| e.kind).collect();
    let key_drop = kinds.iter().position(|k| *k == "SlotSetKey").unwrap();
    let first_pk = kinds
        .iter()
        .position(|k| *k == "SlotSetRecipientPk")
        .unwrap();
    assert!(key_drop < first_pk, "events: {kinds:?}");
}
