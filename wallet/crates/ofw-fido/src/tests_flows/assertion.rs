use ofw_keyslot::{FidoUv, SecurityKeyParams};

use super::{bytes, salt1, Run, RP};
use crate::cbor::decode;
use crate::testing::InfoSpec;
use crate::{FidoError, Permission, Status, UvPath, UvSetting};

fn enrolled(info: InfoSpec, setting: UvSetting) -> (Run, SecurityKeyParams) {
    let mut run = Run::new(info);
    let entry = run.enroll(setting).unwrap();
    (run, entry)
}

#[test]
fn a_pin_unlock_yields_the_output_with_uv() {
    let (mut run, entry) = enrolled(InfoSpec::pin_key(), UvSetting::On);
    assert_eq!(entry.uv, FidoUv::Pin);
    let output = run.unlock(&entry, Some(UvPath::Pin), &salt1()).unwrap();
    let want = run.key.expected_output(&[0x3c; 32], true);
    assert_eq!(bytes(output), want);
}

#[test]
fn the_round_trip_gives_the_same_output_in_new_exchanges() {
    let (mut run, entry) = enrolled(InfoSpec::pin_key(), UvSetting::On);
    let first = run.unlock(&entry, Some(UvPath::Pin), &salt1()).unwrap();
    let second = run.unlock(&entry, Some(UvPath::Pin), &salt1()).unwrap();
    assert_eq!(bytes(first), bytes(second));
    // Enrollment's token, then each unlock's token and hmac-secret input.
    let shared = &run.key.seen.shared;
    assert_eq!(shared.len(), 5);
    assert_eq!(
        shared[1], shared[2],
        "the token's platform key goes into hmac-secret"
    );
    assert_eq!(shared[3], shared[4]);
    assert_ne!(shared[1], shared[3], "each unlock draws a new platform key");
    assert_ne!(shared[0], shared[1]);
}

#[test]
fn a_builtin_uv_unlock_yields_the_output_with_uv() {
    let bio = InfoSpec::pin_key()
        .option("clientPin", None)
        .option("uv", Some(true));
    let (mut run, entry) = enrolled(bio, UvSetting::On);
    assert_eq!(entry.uv, FidoUv::BuiltIn);
    let output = run.unlock(&entry, Some(UvPath::BuiltIn), &salt1()).unwrap();
    assert_eq!(bytes(output), run.key.expected_output(&[0x3c; 32], true));
}

#[test]
fn a_builtin_entry_falls_back_to_the_pin_path() {
    // After a UV lockout the app takes the PIN path, and the PIN token sets UV too.
    let both = InfoSpec::pin_key().option("uv", Some(true));
    let (mut run, mut entry) = enrolled(both, UvSetting::On);
    entry.uv = FidoUv::BuiltIn;
    let output = run.unlock(&entry, Some(UvPath::Pin), &salt1()).unwrap();
    assert_eq!(bytes(output), run.key.expected_output(&[0x3c; 32], true));
}

#[test]
fn a_uv_off_unlock_sends_no_token_and_yields_the_output_without_uv() {
    let (mut run, entry) = enrolled(InfoSpec::pin_key(), UvSetting::Off);
    assert_eq!(entry.uv, FidoUv::Off);
    let output = run.unlock(&entry, None, &salt1()).unwrap();
    assert_eq!(bytes(output), run.key.expected_output(&[0x3c; 32], false));
    let (request, _) = run.log.last().unwrap();
    let params = decode(&request[1..]).unwrap();
    let map = params.as_map().unwrap();
    assert!(
        map.int(6).is_none() && map.int(7).is_none(),
        "no pinUvAuthParam or protocol"
    );
    let options = map.int(5).unwrap().as_map().unwrap();
    assert_eq!(options.text("up").and_then(|v| v.as_bool()), Some(true));
    assert!(options.text("uv").is_none(), "the uv option is never set");
}

#[test]
fn refuses_a_token_that_does_not_fit_the_entry() {
    let (mut run, entry) = enrolled(InfoSpec::pin_key(), UvSetting::On);
    let info = run.info();
    let bare = run.exchange(&info).unwrap();
    assert_eq!(
        bare.assertion(&entry, RP, &salt1(), &mut run.rng)
            .unwrap_err(),
        FidoError::TokenMissing
    );
    let mc = run
        .token(&info, UvPath::Pin, Permission::MakeCredential)
        .unwrap();
    assert_eq!(
        mc.assertion(&entry, RP, &salt1(), &mut run.rng)
            .unwrap_err(),
        FidoError::WrongToken
    );
    let off = SecurityKeyParams {
        uv: FidoUv::Off,
        ..entry
    };
    let ga = run
        .token(&info, UvPath::Pin, Permission::GetAssertion)
        .unwrap();
    assert_eq!(
        ga.assertion(&off, RP, &salt1(), &mut run.rng).unwrap_err(),
        FidoError::TokenUnexpected
    );
}

#[test]
fn refuses_an_entry_the_key_can_no_longer_serve() {
    let (mut run, entry) = enrolled(InfoSpec::pin_key(), UvSetting::Off);
    run.key.info = InfoSpec::pin_key().option("alwaysUv", Some(true));
    assert_eq!(
        run.unlock(&entry, None, &salt1()).unwrap_err(),
        FidoError::AlwaysUv
    );
    let (mut run, entry) = enrolled(InfoSpec::pin_key(), UvSetting::On);
    run.key.info = InfoSpec::pin_key().option("clientPin", Some(false));
    let info = run.info();
    let exchange = run.exchange(&info).unwrap();
    assert_eq!(
        exchange
            .assertion(&entry, RP, &salt1(), &mut run.rng)
            .unwrap_err(),
        FidoError::NoUvPath
    );
}

#[test]
fn refuses_a_credential_id_outside_1_to_1023_bytes() {
    let (mut run, entry) = enrolled(InfoSpec::pin_key(), UvSetting::Off);
    for id in [Vec::new(), vec![1u8; 1024]] {
        let bad = SecurityKeyParams {
            credential_id: id,
            ..entry.clone()
        };
        assert_eq!(
            run.unlock(&bad, None, &salt1()).unwrap_err(),
            FidoError::BadCredentialId
        );
    }
}

#[test]
fn refuses_an_assertion_larger_than_the_keys_limit() {
    let (mut run, entry) = enrolled(InfoSpec::pin_key(), UvSetting::Off);
    let mut small = InfoSpec::pin_key();
    small.max_msg_size = Some(200);
    run.key.info = small;
    assert_eq!(
        run.unlock(&entry, None, &salt1()).unwrap_err(),
        FidoError::RequestTooLarge
    );
}

/// Enrolls with UV off, bends one answer, and returns the unlock's error.
fn bent(bend: impl FnOnce(&mut Run)) -> FidoError {
    let (mut run, entry) = enrolled(InfoSpec::pin_key(), UvSetting::Off);
    bend(&mut run);
    run.unlock(&entry, None, &salt1()).unwrap_err()
}

#[test]
fn refuses_a_wrong_credential_type_id_or_rp() {
    assert_eq!(
        bent(|r| r.key.faults.credential_id = Some(vec![9; 64])),
        FidoError::CredentialMismatch
    );
    for kind in [None, Some("public-kez")] {
        assert_eq!(
            bent(|r| r.key.faults.credential_type = Some(kind)),
            FidoError::Malformed("credential"),
            "{kind:?}"
        );
    }
    assert_eq!(
        bent(|r| r.key.faults.rp_hash = Some([0; 32])),
        FidoError::RpIdMismatch
    );
}

#[test]
fn refuses_invalid_assertion_flags() {
    assert_eq!(
        bent(|r| r.key.faults.clear_flags = 0x01),
        FidoError::NoUserPresence
    );
    assert_eq!(
        bent(|r| r.key.faults.set_flags = 0x04),
        FidoError::UvMismatch
    );
    assert_eq!(
        bent(|r| r.key.faults.set_flags = 0x08),
        FidoError::BackupEligible
    );
    assert_eq!(
        bent(|r| r.key.faults.set_flags = 0x10),
        FidoError::BackupEligible
    );
    assert_eq!(
        bent(|r| r.key.faults.clear_flags = 0x80),
        FidoError::NoExtensions
    );
    assert_eq!(
        bent(|r| r.key.faults.set_flags = 0x40),
        FidoError::AttestedData
    );
}

#[test]
fn refuses_a_short_output_or_bad_signature() {
    assert_eq!(
        bent(|r| r.key.faults.output_len = Some(32)),
        FidoError::HmacSecret
    );
    assert_eq!(
        bent(|r| r.key.faults.bad_signature = true),
        FidoError::BadSignature
    );
}

#[test]
fn refuses_a_uv_flag_missing_from_a_uv_on_answer() {
    let (mut run, entry) = enrolled(InfoSpec::pin_key(), UvSetting::On);
    run.key.faults.clear_flags = 0x04;
    assert_eq!(
        run.unlock(&entry, Some(UvPath::Pin), &salt1()).unwrap_err(),
        FidoError::UvMismatch
    );
}

#[test]
fn reports_the_keys_status_for_a_wrong_key() {
    let (mut run, entry) = enrolled(InfoSpec::pin_key(), UvSetting::Off);
    run.key.credential_id = vec![0xaa; 64];
    assert_eq!(
        run.unlock(&entry, None, &salt1()).unwrap_err(),
        FidoError::Status(Status::NoCredentials)
    );
}

#[test]
fn refuses_a_stored_credential_key_off_the_curve_before_any_draw() {
    let (mut run, mut entry) = enrolled(InfoSpec::pin_key(), UvSetting::Off);
    entry.credential_pk[64] ^= 1;
    let info = run.info();
    let exchange = run.exchange(&info).unwrap();
    let draws = run.rng.log().len();
    assert_eq!(
        exchange
            .assertion(&entry, RP, &salt1(), &mut run.rng)
            .unwrap_err(),
        FidoError::BadCredentialKey
    );
    assert_eq!(run.rng.log().len(), draws, "no draw before the key parses");
}

#[test]
fn verifies_under_the_stored_credential_key() {
    let (mut run, mut entry) = enrolled(InfoSpec::pin_key(), UvSetting::Off);
    let other = p256::SecretKey::from_slice(&[0x77; 32]).unwrap();
    entry.credential_pk = crate::cose::sec1(&crate::testing::public_key(&other));
    assert_eq!(
        run.unlock(&entry, None, &salt1()).unwrap_err(),
        FidoError::BadSignature
    );
}

#[test]
fn a_single_credential_allows_either_answer_shape_and_still_needs_a_signature() {
    let (mut run, entry) = enrolled(InfoSpec::pin_key(), UvSetting::Off);
    let echoed = run.unlock(&entry, None, &salt1()).unwrap();
    run.key.faults.omit_credential = true;
    let omitted = run.unlock(&entry, None, &salt1()).unwrap();
    assert_eq!(bytes(omitted), bytes(echoed));
    run.key.faults.bad_signature = true;
    assert_eq!(
        run.unlock(&entry, None, &salt1()).unwrap_err(),
        FidoError::BadSignature
    );
}
