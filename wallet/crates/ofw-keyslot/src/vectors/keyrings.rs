use crate::fakes::FakeWorld;
use crate::format::{FactorKind, Keyring, Platform};
use crate::keys::{FactorOutput, SlotId, KEY_LEN};
use crate::open::{open_with_outputs, Inputs, MissingFloor, OpenError};
use crate::store::Store;

use super::{parse_cases, secret_binding, split_outputs, Case};

const KEYRINGS_TXT: &str = include_str!("../../tests/vectors/keyrings.txt");
const REKEY_TXT: &str = include_str!("../../tests/vectors/rekey.txt");

fn verify_slot_open(
    case: &Case,
    kr: &Keyring,
    idx: usize,
    want: (&[u8], &[u8]),
    check_unsupported: bool,
) {
    let slot = &kr.slots()[idx];
    let outputs = split_outputs(&case.hex(&format!("slot{idx}_outputs")), &case.name);
    let binding = (kr.header().platform == Platform::Phone)
        .then(|| secret_binding(case.arr(&format!("slot{idx}_binding"))));
    let (store, _) = open_with_outputs(kr, slot.id, &outputs, binding.as_ref())
        .unwrap_or_else(|e| panic!("open {} slot {idx}: {e}", case.name));
    assert_eq!(
        store.master_key().bytes(),
        want.0,
        "{} slot {idx}",
        case.name
    );
    let sk = store.current_state_key().expect("unlocked");
    assert_eq!(sk.as_bytes(), want.1, "{} slot {idx}", case.name);
    check_stale_binding(case, kr, slot.id, idx, &outputs);
    if check_unsupported {
        assert_unsupported_slot_refused(kr, slot.id);
    }
}

fn verify_keyring_case(case: &Case, check_unsupported_open: bool) {
    let platform = Platform::from_code(case.u8("platform")).expect("platform");
    let raw = case.hex("keyring");
    let kr = Keyring::parse(&raw, platform).unwrap_or_else(|e| panic!("parse {}: {e}", case.name));
    assert_eq!(kr.to_bytes(), raw, "{} round trip", case.name);
    let want_mk = case.arr::<KEY_LEN>("master_key");
    let want_sk = case.arr::<KEY_LEN>("state_key");
    for idx in 0..kr.slots().len() {
        verify_slot_open(case, &kr, idx, (&want_mk, &want_sk), check_unsupported_open);
    }
}

fn check_stale_binding(
    case: &Case,
    kr: &Keyring,
    slot_id: SlotId,
    idx: usize,
    outputs: &[FactorOutput],
) {
    let Some(stale_hex) = case.opt_raw(&format!("stale_slot{idx}_binding")) else {
        return;
    };
    let stale_bytes: [u8; KEY_LEN] = ofw_codec::hex::decode(stale_hex)
        .unwrap()
        .try_into()
        .unwrap();
    let stale = secret_binding(stale_bytes);
    let err = open_with_outputs(kr, slot_id, outputs, Some(&stale)).unwrap_err();
    assert_eq!(err, OpenError::WrapFailed, "{} stale slot {idx}", case.name);
}

fn assert_unsupported_slot_refused(kr: &Keyring, slot_id: SlotId) {
    let slot = kr.slots().iter().find(|s| s.id == slot_id).unwrap();
    let Some(unsupported) = slot.entries.iter().find(|e| {
        !matches!(
            e.kind,
            FactorKind::PhonePin
                | FactorKind::Fingerprint
                | FactorKind::Password
                | FactorKind::Keychain
        )
    }) else {
        return;
    };
    let world = FakeWorld::new();
    let err = world
        .with_env(false, |env| {
            Store::open(
                env,
                kr,
                slot_id,
                &Inputs { password: None },
                MissingFloor::Refuse,
            )
        })
        .unwrap_err();
    assert_eq!(err, OpenError::UnsupportedFactor(unsupported.kind));
}

#[test]
fn vector_keyrings_txt() {
    for case in parse_cases(KEYRINGS_TXT) {
        verify_keyring_case(&case, true);
    }
}

#[test]
fn vector_rekey_txt() {
    let cases = parse_cases(REKEY_TXT);
    assert_eq!(cases.len(), 2);
    for case in cases {
        verify_keyring_case(&case, false);
    }
}
