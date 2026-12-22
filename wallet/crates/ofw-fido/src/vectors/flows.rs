//! Whole unlocks and enrollments: every request byte for byte, and each answer's result.

use ofw_keyslot::{FidoUv, SecurityKeyParams, SlotId};

use super::{cases, Case};
use crate::testing::{allow_pin, ScriptedEntropy};
use crate::{Creation, Draw, Exchange, FidoPin, Info, Permission, Request, RpId, Salt1, UvSetting};

const FLOWS: &str = include_str!("../../tests/vectors/flows.txt");
const RP: RpId = RpId::Signer;

fn uv(code: u8) -> FidoUv {
    match code {
        0 => FidoUv::Off,
        1 => FidoUv::Pin,
        2 => FidoUv::BuiltIn,
        _ => panic!("uv code"),
    }
}

/// Starts the case's exchange and, when the case has one, takes its token.
fn exchange(
    case: &Case,
    info: &Info,
    rng: &mut ScriptedEntropy,
    permission: Permission,
) -> Exchange {
    rng.queue(Draw::FidoKeyAgreement, case.hex("platform_sk"));
    let exchange = Exchange::begin(info, &case.hex("key_agreement"), rng).unwrap();
    if !case.has("token_request") {
        return exchange;
    }
    let (exchange, request): (Exchange, Request) = if case.has("pin") {
        rng.queue(Draw::FidoIv, case.hex("iv_pin"));
        let pin = FidoPin::from_bytes(&case.hex("pin")).unwrap();
        exchange
            .pin_token_request(&pin, permission, RP, rng)
            .unwrap()
    } else {
        exchange.uv_token_request(permission, RP).unwrap()
    };
    assert_eq!(
        request.as_bytes(),
        case.hex("token_request"),
        "{}",
        case.name
    );
    exchange.accept_token(&case.hex("token_response")).unwrap()
}

fn check_retries(info: &Info, retries: &Case) {
    let request = info.pin_retries_request().unwrap();
    assert_eq!(request.as_bytes(), retries.hex("request"));
    assert!(allow_pin(&retries.hex("response"), false).unwrap());
}

fn unlock(case: &Case, retries: &Case) {
    let info = Info::parse(&case.hex("info")).unwrap();
    let mut rng = ScriptedEntropy::new();
    let entry = SecurityKeyParams {
        uv: uv(case.u8("uv")),
        transports: 1,
        aaguid: [0; 16],
        credential_pk: case.arr("credential_pk"),
        credential_id: case.hex("credential_id"),
    };
    info.check_entry(&entry, RP).unwrap();
    if case.has("pin") {
        check_retries(&info, retries);
    }
    let exchange = exchange(case, &info, &mut rng, Permission::GetAssertion);
    rng.queue(Draw::FidoClientDataHash, case.hex("client_data_hash"));
    rng.queue(Draw::FidoIv, case.hex("iv_salt"));
    let salt1 = Salt1::from_bytes(&case.arr("salt1"));
    let (request, pending) = exchange.assertion(&entry, RP, &salt1, &mut rng).unwrap();
    assert_eq!(
        request.as_bytes(),
        case.hex("assertion_request"),
        "{}",
        case.name
    );
    let mut output = pending.finish(&case.hex("assertion_response")).unwrap();
    assert_eq!(output.as_mut_bytes(), case.hex("output"), "{}", case.name);
}

fn enrollment_setting(case: &Case) -> UvSetting {
    let setting = match case.raw("setting") {
        "on" => UvSetting::On,
        "off" => UvSetting::Off,
        other => panic!("unknown UV setting {other}"),
    };
    if !case.has("platform_sk") {
        assert_eq!(setting, UvSetting::Off, "tokenless enrollment needs UV off");
    }
    setting
}

fn enroll(case: &Case) {
    let info = Info::parse(&case.hex("info")).unwrap();
    let mut rng = ScriptedEntropy::new();
    let slot = SlotId::new(case.arr("slot_id"));
    let setting = enrollment_setting(case);
    let path = info.check_enrollment(setting, RP).unwrap();
    assert_eq!(path.is_some(), case.has("platform_sk"));
    let (request, pending) = if path.is_some() {
        let exchange = exchange(case, &info, &mut rng, Permission::MakeCredential);
        rng.queue(Draw::FidoClientDataHash, case.hex("client_data_hash"));
        exchange.credential(setting, RP, slot, &mut rng).unwrap()
    } else {
        rng.queue(Draw::FidoClientDataHash, case.hex("client_data_hash"));
        Creation::tokenless(&info, RP, slot, &mut rng).unwrap()
    };
    assert_eq!(
        request.as_bytes(),
        case.hex("credential_request"),
        "{}",
        case.name
    );
    let entry = pending
        .finish(&case.hex("credential_response"), case.u8("transports"))
        .unwrap();
    check_entry(case, &entry);
}

fn check_entry(case: &Case, entry: &SecurityKeyParams) {
    assert_eq!(entry.uv.code(), case.u8("uv"), "{}", case.name);
    assert_eq!(entry.transports, case.u8("transports"));
    assert_eq!(entry.aaguid.to_vec(), case.hex("aaguid"));
    assert_eq!(entry.credential_pk.to_vec(), case.hex("credential_pk"));
    assert_eq!(entry.credential_id, case.hex("credential_id"));
}

#[test]
fn every_request_and_answer_matches_the_independent_script() {
    let all = cases(FLOWS);
    assert_eq!(Info::request().as_bytes(), all[0].hex("request"));
    let info = Info::parse(&all[3].hex("info")).unwrap();
    assert_eq!(
        info.key_agreement_request().unwrap().as_bytes(),
        all[2].hex("request")
    );
    let mut ran = 0;
    for case in &all[3..] {
        if case.name.starts_with("unlock-") {
            unlock(case, &all[1]);
        } else {
            enroll(case);
        }
        ran += 1;
    }
    assert_eq!(ran, 8);
}

#[test]
#[should_panic(expected = "tokenless enrollment needs UV off")]
fn tokenless_enrollment_rejects_a_vector_requesting_uv() {
    let mut case = cases(FLOWS)
        .into_iter()
        .find(|case| case.name == "enroll-tokenless")
        .unwrap();
    case.fields.insert("setting".into(), "on".into());
    enroll(&case);
}

#[test]
#[should_panic(expected = "PinBlocked")]
fn pin_unlock_stops_at_a_blocked_retry_vector() {
    let mut all = cases(FLOWS);
    all[1].fields.insert("response".into(), "00a10300".into());
    let pin = all.iter().find(|case| case.name == "unlock-pin").unwrap();
    unlock(pin, &all[1]);
}
