use hpke::Deserializable;

use crate::derive::{derive_slot_keypair, derive_slot_set_key, derive_state_key, KemPrivateKey};
use crate::entropy::Draw;
use crate::fakes::ScriptedEntropy;
use crate::format::HEADER_LEN;
use crate::keys::{
    BindingAnswer, BindingId, MasterKey, SenderSk, SlotId, SlotSeed, StoreId, KEY_LEN, POINT_LEN,
};
use crate::slot_set::seal_slot_set_plaintext;
use crate::wrap::{hpke_open_in_place, hpke_seal_in_place, open_wrap, seal_wrap, RawPsk, WrapMode};

use super::{parse_cases, secret_binding, Case};

const HPKE_TXT: &str = include_str!("../../tests/vectors/hpke.txt");
const WRAP_TXT: &str = include_str!("../../tests/vectors/wrap.txt");
const SLOT_SET_TXT: &str = include_str!("../../tests/vectors/slot_set.txt");

const TAG_LEN: usize = 16;

fn raw_psk<'a>(mode: u8, psk: &'a [u8], psk_id: &'a [u8]) -> RawPsk<'a> {
    match mode {
        2 => RawPsk::None,
        3 => RawPsk::Psk { psk, psk_id },
        other => panic!("unexpected hpke mode {other}"),
    }
}

fn verify_hpke_case(case: &Case) {
    let mode = case.u8("mode");
    let (psk, psk_id) = (case.hex("psk"), case.hex("psk_id"));
    let mut rng = ScriptedEntropy::new();
    rng.queue(Draw::WrapEphemeral, case.hex("ikm_e"));
    let mut buf = case.hex("pt");
    let (enc, tag) = hpke_seal_in_place(
        raw_psk(mode, &psk, &psk_id),
        &case.arr::<POINT_LEN>("pk_r"),
        &case.arr::<KEY_LEN>("sk_s"),
        &case.arr::<POINT_LEN>("pk_s"),
        &case.hex("info"),
        &case.hex("aad"),
        &mut buf,
        &mut rng,
    )
    .expect("hpke seal");
    let mut got_ct = buf;
    got_ct.extend_from_slice(&tag);
    assert_eq!(enc.as_slice(), case.hex("enc").as_slice(), "{}", case.name);
    assert_eq!(got_ct, case.hex("ct"), "{}", case.name);
    verify_hpke_open(case, mode, &psk, &psk_id, &enc, &got_ct);
}

fn verify_hpke_open(
    case: &Case,
    mode: u8,
    psk: &[u8],
    psk_id: &[u8],
    enc: &[u8; POINT_LEN],
    ct: &[u8],
) {
    let ct_len = ct.len() - TAG_LEN;
    let mut open_buf = ct[..ct_len].to_vec();
    let tag_arr: [u8; TAG_LEN] = ct[ct_len..].try_into().unwrap();
    let sk_r = KemPrivateKey::from_bytes(&case.arr::<KEY_LEN>("sk_r")).expect("sk_r");
    hpke_open_in_place(
        raw_psk(mode, psk, psk_id),
        &sk_r,
        &case.arr::<POINT_LEN>("pk_s"),
        enc,
        &case.hex("info"),
        &case.hex("aad"),
        &mut open_buf,
        &tag_arr,
    )
    .expect("hpke open");
    assert_eq!(open_buf, case.hex("pt"), "{}", case.name);
}

#[test]
fn vector_hpke_txt() {
    for case in parse_cases(HPKE_TXT) {
        verify_hpke_case(&case);
    }
}

fn parse_wrap_binding(case: &Case) -> Option<(BindingAnswer, BindingId, SlotId)> {
    (case.u8("mode") == 3).then(|| {
        let pid = case.hex("psk_id");
        let binding_id = BindingId::new(pid[28..44].try_into().unwrap());
        let slot_id = SlotId::new(pid[44..60].try_into().unwrap());
        (secret_binding(case.arr("psk")), binding_id, slot_id)
    })
}

fn wrap_mode(binding_opt: &Option<(BindingAnswer, BindingId, SlotId)>) -> WrapMode<'_> {
    match binding_opt {
        Some((binding, binding_id, slot_id)) => WrapMode::Phone {
            binding,
            binding_id: *binding_id,
            slot_id: *slot_id,
        },
        None => WrapMode::Desktop,
    }
}

fn load_wrap_secrets(case: &Case) -> (crate::derive::SlotKeyPair, SenderSk, MasterKey) {
    let mut seed = SlotSeed::alloc_zeroed();
    seed.bytes_mut()
        .copy_from_slice(&case.arr::<KEY_LEN>("seed"));
    let mut sender_sk = SenderSk::alloc_zeroed();
    sender_sk
        .bytes_mut()
        .copy_from_slice(&case.arr::<KEY_LEN>("sender_sk"));
    let mut mk = MasterKey::alloc_zeroed();
    mk.bytes_mut()
        .copy_from_slice(&case.arr::<KEY_LEN>("master_key"));
    (derive_slot_keypair(&seed), sender_sk, mk)
}

fn seal_wrap_case(
    case: &Case,
    kp: &crate::derive::SlotKeyPair,
    sender_sk: &SenderSk,
    mk: &MasterKey,
    binding_opt: &Option<(BindingAnswer, BindingId, SlotId)>,
) -> crate::wrap::WrappedKey {
    let mut rng = ScriptedEntropy::new();
    rng.queue(Draw::WrapEphemeral, case.hex("ikm_e"));
    let (spk, hdr, tr) = (
        case.arr("sender_pk"),
        case.arr("header"),
        case.arr("transcript"),
    );
    seal_wrap(
        wrap_mode(binding_opt),
        &kp.pk,
        sender_sk,
        &spk,
        &hdr,
        &tr,
        mk,
        &mut rng,
    )
    .expect("seal_wrap")
}

fn open_wrap_case(
    case: &Case,
    kp: &crate::derive::SlotKeyPair,
    binding_opt: &Option<(BindingAnswer, BindingId, SlotId)>,
    wrapped: &crate::wrap::WrappedKey,
) -> MasterKey {
    let (spk, hdr, tr) = (
        case.arr("sender_pk"),
        case.arr("header"),
        case.arr("transcript"),
    );
    open_wrap(
        wrap_mode(binding_opt),
        &kp.sk,
        &spk,
        &hdr,
        &tr,
        &wrapped.enc,
        &wrapped.ct,
    )
    .expect("open_wrap")
}

fn verify_wrap_case(case: &Case) {
    let (kp, sender_sk, mk) = load_wrap_secrets(case);
    let binding_opt = parse_wrap_binding(case);
    let wrapped = seal_wrap_case(case, &kp, &sender_sk, &mk, &binding_opt);
    assert_eq!(
        wrapped.enc.as_slice(),
        case.hex("enc").as_slice(),
        "{}",
        case.name
    );
    assert_eq!(
        wrapped.ct.as_slice(),
        case.hex("ct").as_slice(),
        "{}",
        case.name
    );
    let opened = open_wrap_case(case, &kp, &binding_opt, &wrapped);
    assert_eq!(opened.bytes(), mk.bytes(), "{}", case.name);
}

#[test]
fn vector_wrap_txt() {
    for case in parse_cases(WRAP_TXT) {
        verify_wrap_case(&case);
    }
}

fn verify_slot_set_case(case: &Case) {
    let mut mk = MasterKey::alloc_zeroed();
    mk.bytes_mut()
        .copy_from_slice(&case.arr::<KEY_LEN>("master_key"));
    let store_id = StoreId::new(case.arr("store_id"));
    let r = case.arr::<KEY_LEN>("r");
    let header = case.arr::<HEADER_LEN>("header");
    let plaintext = case.hex("plaintext");

    assert_eq!(
        derive_slot_set_key(&r, store_id, &mk).bytes(),
        case.hex("slot_set_key").as_slice(),
        "{}",
        case.name
    );
    assert_eq!(
        derive_state_key(store_id, &mk).as_bytes(),
        case.hex("state_key").as_slice(),
        "{}",
        case.name
    );
    let mut rng = ScriptedEntropy::new();
    rng.queue(Draw::SlotSetR, r.to_vec());
    let sealed = seal_slot_set_plaintext(&mk, store_id, &header, &plaintext, &mut rng).unwrap();
    assert_eq!(sealed, case.hex("sealed"), "{}", case.name);
}

#[test]
fn vector_slot_set_txt() {
    for case in parse_cases(SLOT_SET_TXT) {
        verify_slot_set_case(&case);
    }
}
