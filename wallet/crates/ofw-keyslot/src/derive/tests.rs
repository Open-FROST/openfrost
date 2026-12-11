use hpke::kem::{DhP256HkdfSha256, Kem};
use hpke::{Deserializable, Serializable};

use super::{
    bind_message, derive_sender_keypair, derive_slot_keypair, derive_slot_public_key,
    derive_slot_set_key, derive_state_key, factor_message, psk_id, slot_seed, slot_transcript,
    BIND_MESSAGE_LEN, FACTOR_MESSAGE_LEN, L_BIND, L_HMAC, L_PSK, PSK_ID_LEN,
};
use crate::entropy::Draw;
use crate::fakes::ScriptedEntropy;
use crate::format::{FactorKind, STATIC_HEADER_LEN};
use crate::keys::{BindingId, FactorOutput, MasterKey, Salt, SlotId, StoreId, POINT_LEN};
use crate::wipe::test_hooks;

#[test]
fn factor_message_layout_has_single_nul_separator() {
    let store = StoreId::new([0x11; 16]);
    let slot = SlotId::new([0x22; 16]);
    let salt = Salt::new([0x44; 32]);
    let m = factor_message(store, slot, FactorKind::PhonePin, salt);
    assert_eq!(m.len(), FACTOR_MESSAGE_LEN);
    assert_eq!(&m[..25], L_HMAC);
    assert_eq!(m[25], 0x00);
    assert_eq!(&m[26..42], store.as_bytes());
    assert_eq!(&m[42..58], slot.as_bytes());
    assert_eq!(m[58], 0x01);
    assert_eq!(&m[59..91], salt.as_bytes());
}

#[test]
fn bind_message_and_psk_id_layouts_have_single_nul_separator() {
    let store = StoreId::new([0x11; 16]);
    let slot = SlotId::new([0x22; 16]);
    let bind = BindingId::new([0x33; 16]);
    let mb = bind_message(store, bind, slot);
    assert_eq!(mb.len(), BIND_MESSAGE_LEN);
    assert_eq!((&mb[..25], mb[25]), (L_BIND, 0x00));
    assert_eq!(
        (&mb[26..42], &mb[42..58], &mb[58..74]),
        (
            store.as_bytes().as_slice(),
            bind.as_bytes().as_slice(),
            slot.as_bytes().as_slice()
        )
    );

    let pid = psk_id(bind, slot);
    assert_eq!(pid.len(), PSK_ID_LEN);
    assert_eq!((&pid[..27], pid[27]), (L_PSK, 0x00));
    assert_eq!(
        (&pid[28..44], &pid[44..60]),
        (bind.as_bytes().as_slice(), slot.as_bytes().as_slice())
    );
}

#[test]
fn slot_transcript_and_seed_commit_to_inputs_and_wipe_hkdf() {
    let static_a = [0x01; STATIC_HEADER_LEN];
    let mut static_b = static_a;
    static_b[86] ^= 1;
    let t_a = slot_transcript(&static_a, b"desc-a");
    let t_b = slot_transcript(&static_b, b"desc-a");
    assert_ne!(t_a, t_b);
    assert_ne!(t_a, slot_transcript(&static_a, b"desc-b"));

    let (mut out1, mut out2) = (FactorOutput::zeroed(), FactorOutput::zeroed());
    out1.as_mut_bytes().fill(0xaa);
    out2.as_mut_bytes().fill(0xbb);
    test_hooks::clear();
    let seed_a = slot_seed(&t_a, &[out1]);
    assert!(test_hooks::take()
        .iter()
        .any(|e| e.kind == "Hkdf" && e.len > 0 && e.all_zero));
    assert_ne!(seed_a.bytes(), slot_seed(&t_b, &[out2]).bytes());
}

#[test]
fn derive_slot_keypair_matches_sk_to_pk_and_wipes_pk_guard() {
    let t = slot_transcript(&[0x01; STATIC_HEADER_LEN], b"desc-a");
    let mut out = FactorOutput::zeroed();
    out.as_mut_bytes().fill(0xaa);
    let seed = slot_seed(&t, &[out]);

    test_hooks::clear();
    let kp = derive_slot_keypair(&seed);
    let events = test_hooks::take();
    assert!(events
        .iter()
        .any(|e| e.kind == "DerivedPk" && e.len > 0 && e.all_zero));
    assert_eq!(format!("{kp:?}"), "SlotKeyPair(..)");

    let expected_pk = DhP256HkdfSha256::sk_to_pk(&kp.sk);
    let mut expected_bytes = [0u8; POINT_LEN];
    expected_pk.write_exact(&mut expected_bytes);
    assert_eq!(kp.pk.bytes(), &expected_bytes);
}

#[test]
fn derive_slot_public_key_matches_keypair_and_wipes_pk_guard() {
    let t = slot_transcript(&[0x01; STATIC_HEADER_LEN], b"desc-pub");
    let mut out = FactorOutput::zeroed();
    out.as_mut_bytes().fill(0xcc);
    let seed = slot_seed(&t, &[out]);

    test_hooks::clear();
    let pk_only = derive_slot_public_key(&seed);
    let events = test_hooks::take();
    assert!(events
        .iter()
        .any(|e| e.kind == "DerivedPk" && e.len > 0 && e.all_zero));
    let kp = derive_slot_keypair(&seed);
    assert_eq!(pk_only.bytes(), kp.pk.bytes());
}

#[test]
fn sender_keypair_derivation_draws_from_entropy_and_matches_pk() {
    let mut rng = ScriptedEntropy::new();
    rng.queue(Draw::SenderKey, vec![0x77; 32]);
    let (sk, pk) = derive_sender_keypair(&mut rng).expect("sender keypair");
    assert_eq!(rng.log(), &[(Draw::SenderKey, 32)]);

    let parsed_sk =
        <DhP256HkdfSha256 as Kem>::PrivateKey::from_bytes(sk.bytes()).expect("valid scalar");
    let expected_pk = DhP256HkdfSha256::sk_to_pk(&parsed_sk);
    let mut expected_bytes = [0u8; POINT_LEN];
    expected_pk.write_exact(&mut expected_bytes);
    assert_eq!(pk, expected_bytes);
}

#[test]
fn state_and_slot_set_derivations_separate_keys_and_wipe_hkdf() {
    let mut mk = MasterKey::alloc_zeroed();
    mk.bytes_mut().fill(0x55);
    let store = StoreId::new([0x10; 16]);
    test_hooks::clear();
    let skey = derive_state_key(store, &mk);
    let set1 = derive_slot_set_key(&[0x01; 32], store, &mk);
    let set2 = derive_slot_set_key(&[0x02; 32], store, &mk);
    let wiped = test_hooks::take()
        .into_iter()
        .filter(|e| e.kind == "Hkdf" && e.all_zero)
        .count();
    assert!(wiped >= 3);
    assert_ne!(skey.as_bytes(), set1.bytes());
    assert_ne!(set1.bytes(), set2.bytes());
}
