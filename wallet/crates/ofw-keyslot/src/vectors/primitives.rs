use hpke::Serializable;

use crate::derive::{
    bind_message, derive_sender_keypair, derive_slot_keypair, factor_message, psk_id, slot_seed,
    slot_transcript,
};
use crate::entropy::Draw;
use crate::fakes::ScriptedEntropy;
use crate::format::{FactorKind, PasswordParams, STATIC_HEADER_LEN};
use crate::keys::{BindingId, FactorOutput, Salt, SlotId, SlotSeed, StoreId, KEY_LEN};
use crate::password::{argon2id_into, derive_password_output, Password};

use super::{parse_cases, split_outputs, Case};

const MESSAGES_TXT: &str = include_str!("../../tests/vectors/messages.txt");
const ARGON2ID_TXT: &str = include_str!("../../tests/vectors/argon2id.txt");
const DERIVE_KEYPAIR_TXT: &str = include_str!("../../tests/vectors/derive_keypair.txt");
const DERIVE_TXT: &str = include_str!("../../tests/vectors/derive.txt");

#[test]
fn vector_messages_txt() {
    for case in parse_cases(MESSAGES_TXT) {
        let store_id = StoreId::new(case.arr("store_id"));
        let slot_id = SlotId::new(case.arr("slot_id"));
        let binding_id = BindingId::new(case.arr("binding_id"));
        let kind = FactorKind::from_code(case.u8("kind")).expect("factor kind");
        let salt = Salt::new(case.arr("salt"));

        let got_m = factor_message(store_id, slot_id, kind, salt);
        let got_bind = bind_message(store_id, binding_id, slot_id);
        let got_psk = psk_id(binding_id, slot_id);
        assert_eq!(got_m.as_slice(), case.hex("m").as_slice(), "{}", case.name);
        assert_eq!(
            got_bind.as_slice(),
            case.hex("m_bind").as_slice(),
            "{}",
            case.name
        );
        assert_eq!(
            got_psk.as_slice(),
            case.hex("psk_id").as_slice(),
            "{}",
            case.name
        );
    }
}

fn verify_argon2_case(case: &Case) {
    let (pwd, salt, secret, ad) = (
        case.hex("password"),
        case.hex("salt"),
        case.hex("secret"),
        case.hex("ad"),
    );
    let want = case.arr::<KEY_LEN>("output");
    let mut got = FactorOutput::zeroed();
    argon2id_into(
        &pwd,
        &salt,
        case.u32("memory_kib"),
        case.u32("passes"),
        case.u32("lanes"),
        (!secret.is_empty()).then_some(secret.as_slice()),
        (!ad.is_empty()).then_some(ad.as_slice()),
        got.as_mut_bytes(),
    )
    .expect("argon2id_into");
    assert_eq!(got.bytes(), &want, "{}", case.name);
    if secret.is_empty() && ad.is_empty() && salt.len() == KEY_LEN {
        let checked = Password::from_bytes(&pwd).expect("valid password");
        let salt_val = Salt::new(salt.try_into().unwrap());
        let pinned = derive_password_output(&checked, salt_val, PasswordParams::PINNED).unwrap();
        assert_eq!(pinned.bytes(), &want, "{} pinned", case.name);
    }
}

#[test]
fn vector_argon2id_txt() {
    for case in parse_cases(ARGON2ID_TXT) {
        verify_argon2_case(&case);
    }
}

#[test]
fn vector_derive_keypair_txt() {
    let cases = parse_cases(DERIVE_KEYPAIR_TXT);
    assert_eq!(cases.len(), 80);
    for case in cases {
        let mut rng = ScriptedEntropy::new();
        rng.queue(Draw::SenderKey, case.hex("ikm"));
        let (sk, pk) = derive_sender_keypair(&mut rng).expect("derive_sender_keypair");
        assert_eq!(sk.bytes(), case.hex("sk").as_slice(), "{}", case.name);
        assert_eq!(pk.as_slice(), case.hex("pk").as_slice(), "{}", case.name);
    }
}

fn verify_derive_case(case: &Case) {
    let static_header: [u8; STATIC_HEADER_LEN] = case.arr("static_header");
    let description = case.hex("description");
    let outputs = split_outputs(&case.hex("outputs"), &case.name);

    let transcript = slot_transcript(&static_header, &description);
    assert_eq!(
        transcript.as_slice(),
        case.hex("transcript").as_slice(),
        "{}",
        case.name
    );

    let seed = slot_seed(&transcript, &outputs);
    assert_eq!(seed.bytes(), case.hex("seed").as_slice(), "{}", case.name);

    let mut seeded = SlotSeed::alloc_zeroed();
    seeded.bytes_mut().copy_from_slice(seed.bytes());
    let kp = derive_slot_keypair(&seeded);
    assert_eq!(
        kp.sk.to_bytes().as_slice(),
        case.hex("sk").as_slice(),
        "{}",
        case.name
    );
    assert_eq!(kp.pk.bytes(), case.hex("pk").as_slice(), "{}", case.name);
}

#[test]
fn vector_derive_txt() {
    for case in parse_cases(DERIVE_TXT) {
        verify_derive_case(&case);
    }
}
