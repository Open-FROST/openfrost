use ofw_keyslot::{FidoUv, SlotId, TRANSPORT_NFC, TRANSPORT_USB};

use super::{Run, RP};
use crate::cbor::{decode, Value};
use crate::testing::InfoSpec;
use crate::{Creation, FidoError, Permission, UvPath, UvSetting};

fn params(request: &[u8]) -> crate::cbor::Value<'_> {
    decode(&request[1..]).unwrap()
}

#[test]
fn the_credential_wipes_the_token_once_it_is_used() {
    let mut run = Run::new(InfoSpec::pin_key());
    let info = run.info();
    let mut exchange = run
        .token(&info, UvPath::Pin, Permission::MakeCredential)
        .unwrap();
    let hook = exchange.token().unwrap().record_on_drop();
    let slot = SlotId::new([0x51; 16]);
    exchange
        .credential(UvSetting::On, RP, slot, &mut run.rng)
        .unwrap();
    let snapshot = hook.lock().unwrap().take().expect("the token dropped");
    assert_eq!(snapshot.bytes, vec![0; 32]);
}

#[test]
fn keeps_the_credentials_aaguid_when_it_differs_from_get_info() {
    // The AAGUID is a hint of the model, so a mismatch never refuses.
    let mut run = Run::new(InfoSpec::pin_key());
    let info = run.info();
    let exchange = run
        .token(&info, UvPath::Pin, Permission::MakeCredential)
        .unwrap();
    let slot = SlotId::new([0x51; 16]);
    let (request, pending) = exchange
        .credential(UvSetting::On, RP, slot, &mut run.rng)
        .unwrap();
    run.key.info.aaguid = vec![0x77; 16];
    let answer = run.send(&request);
    let entry = pending.finish(&answer, TRANSPORT_NFC).unwrap();
    assert_ne!(info.aaguid(), entry.aaguid);
    assert_eq!(entry.aaguid, [0x77; 16]);
}

#[test]
fn enrollment_records_the_entry_design_24_names() {
    let mut run = Run::new(InfoSpec::pin_key());
    let entry = run.enroll(UvSetting::On).unwrap();
    assert_eq!(entry.uv, FidoUv::Pin);
    assert_eq!(entry.transports, TRANSPORT_NFC);
    assert_eq!(entry.aaguid, [0xee; 16]);
    assert_eq!(entry.credential_pk, run.key.credential_pk());
    assert_eq!(entry.credential_id, run.key.credential_id);
}

#[test]
fn the_request_asks_for_hmac_secret_credprotect_and_es256_alone() {
    let mut run = Run::new(InfoSpec::pin_key());
    run.enroll(UvSetting::On).unwrap();
    let (request, _) = run.log.last().unwrap();
    assert_eq!(request[0], 0x01);
    let value = params(request);
    let map = value.as_map().unwrap();
    let rp = map.int(2).unwrap().as_map().unwrap();
    assert_eq!(
        rp.text("id").and_then(|v| v.as_text()),
        Some("openfrost:signer")
    );
    assert_eq!(rp.text("name").and_then(|v| v.as_text()), Some("OpenFROST"));
    let user = map.int(3).unwrap().as_map().unwrap();
    assert_eq!(
        user.text("id").and_then(|v| v.as_bytes()),
        Some(&[0x51u8; 16][..])
    );
    assert_eq!(user.text("name").and_then(|v| v.as_text()), Some("keyslot"));
    let algs = map.int(4).unwrap().as_array().unwrap();
    assert_eq!(algs.len(), 1);
    let ext = map.int(6).unwrap().as_map().unwrap();
    assert_eq!(ext.text("credProtect").and_then(|v| v.as_uint()), Some(3));
    assert_eq!(ext.text("hmac-secret").and_then(Value::as_bool), Some(true));
    let options = map.int(7).unwrap().as_map().unwrap();
    assert_eq!(options.text("rk").and_then(|v| v.as_bool()), Some(false));
    assert_eq!(options.len(), 1, "never the uv option");
    assert_eq!(map.int(9).and_then(|v| v.as_uint()), Some(2));
}

#[test]
fn a_pending_creation_hides_debug() {
    let mut run = Run::new(InfoSpec::pin_key());
    let info = run.info();
    let exchange = run
        .token(&info, UvPath::Pin, Permission::MakeCredential)
        .unwrap();
    let slot = SlotId::new([1; 16]);
    let (_, pending) = exchange
        .credential(UvSetting::On, RP, slot, &mut run.rng)
        .unwrap();
    assert_eq!(format!("{pending:?}"), "Creation(..)");
}

#[test]
fn uv_off_still_verifies_at_creation_and_asks_for_level_2() {
    let mut run = Run::new(InfoSpec::pin_key());
    let entry = run.enroll(UvSetting::Off).unwrap();
    assert_eq!(entry.uv, FidoUv::Off);
    let (request, _) = run.log.last().unwrap();
    let value = params(request);
    let map = value.as_map().unwrap();
    assert!(map.int(8).is_some(), "creation carries pinUvAuthParam");
    let ext = map.int(6).unwrap().as_map().unwrap();
    assert_eq!(ext.text("credProtect").and_then(|v| v.as_uint()), Some(2));
}

#[test]
fn a_key_without_verification_enrolls_without_a_token() {
    let bare = InfoSpec::pin_key()
        .option("clientPin", Some(false))
        .option("rk", None);
    let mut run = Run::new(bare);
    let entry = run.enroll(UvSetting::Off).unwrap();
    assert_eq!(entry.uv, FidoUv::Off);
    let (request, _) = run.log.last().unwrap();
    let value = params(request);
    let map = value.as_map().unwrap();
    assert!(map.int(8).is_none() && map.int(9).is_none());
    assert!(
        map.int(7).is_none(),
        "no rk option for a key that doesn't list rk"
    );
}

#[test]
fn a_key_whose_verification_the_app_cannot_use_enrolls_without_a_token() {
    // A PIN is set, noMcGaPermissionsWithClientPin closes the PIN path, and makeCredUvNotRqd is
    // true, so design 24 allows tokenless creation.
    let locked = InfoSpec::pin_key().option("noMcGaPermissionsWithClientPin", Some(true));
    let mut run = Run::new(locked);
    assert_eq!(run.info().creation_path(), Ok(None));
    let entry = run.enroll(UvSetting::Off).unwrap();
    assert_eq!(entry.uv, FidoUv::Off);
    let (request, _) = run.log.last().unwrap();
    let value = params(request);
    let map = value.as_map().unwrap();
    assert!(map.int(8).is_none() && map.int(9).is_none(), "no token");
    let options = map.int(7).unwrap().as_map().unwrap();
    assert_eq!(options.text("rk").and_then(|v| v.as_bool()), Some(false));
    let output = run.unlock(&entry, None, &super::salt1()).unwrap();
    let want = run.key.expected_output(&[0x3c; 32], false);
    assert_eq!(super::bytes(output), want);
}

#[test]
fn tokenless_creation_refuses_a_key_with_a_usable_path() {
    let mut run = Run::new(InfoSpec::pin_key());
    let info = run.info();
    let slot = SlotId::new([1; 16]);
    assert_eq!(
        Creation::tokenless(&info, RP, slot, &mut run.rng).unwrap_err(),
        FidoError::TokenMissing
    );
    let mut locked = InfoSpec::pin_key().option("makeCredUvNotRqd", None);
    locked
        .options
        .push(("noMcGaPermissionsWithClientPin", true));
    let mut run = Run::new(locked);
    let info = run.info();
    assert_eq!(
        Creation::tokenless(&info, RP, slot, &mut run.rng).unwrap_err(),
        FidoError::CannotEnroll
    );
}

#[test]
fn refuses_tokens_from_the_wrong_path_or_permission() {
    let both = InfoSpec::pin_key().option("uv", Some(true));
    let mut run = Run::new(both);
    let info = run.info();
    let slot = SlotId::new([1; 16]);
    let builtin = run
        .token(&info, UvPath::BuiltIn, Permission::MakeCredential)
        .unwrap();
    assert_eq!(
        builtin
            .credential(UvSetting::On, RP, slot, &mut run.rng)
            .unwrap_err(),
        FidoError::WrongToken,
        "the PIN path comes first"
    );
    let ga = run
        .token(&info, UvPath::Pin, Permission::GetAssertion)
        .unwrap();
    assert_eq!(
        ga.credential(UvSetting::On, RP, slot, &mut run.rng)
            .unwrap_err(),
        FidoError::WrongToken
    );
    let bare = run.exchange(&info).unwrap();
    assert_eq!(
        bare.credential(UvSetting::On, RP, slot, &mut run.rng)
            .unwrap_err(),
        FidoError::TokenMissing
    );
}

#[test]
fn refuses_uv_off_on_a_key_that_always_verifies() {
    let always = InfoSpec::pin_key()
        .option("alwaysUv", Some(true))
        .option("makeCredUvNotRqd", None);
    let mut run = Run::new(always);
    assert_eq!(run.enroll(UvSetting::Off), Err(FidoError::AlwaysUv));
    assert!(run.enroll(UvSetting::On).is_ok());
}

#[test]
fn refuses_a_credential_whose_assertion_would_never_fit() {
    let mut run = Run::new(InfoSpec::pin_key());
    run.key.credential_id = vec![4; 900];
    assert_eq!(run.enroll(UvSetting::On), Err(FidoError::RequestTooLarge));
    run.key.info.max_msg_size = Some(1400);
    assert!(run.enroll(UvSetting::On).is_ok());
}

#[test]
fn refuses_a_credential_request_larger_than_the_keys_limit() {
    let mut bare = InfoSpec::pin_key().option("clientPin", Some(false));
    bare.max_msg_size = Some(150);
    let mut run = Run::new(bare);
    let info = run.info();
    assert_eq!(
        Creation::tokenless(&info, RP, SlotId::new([1; 16]), &mut run.rng).unwrap_err(),
        FidoError::RequestTooLarge
    );
}

#[test]
fn refuses_transports_outside_nfc_and_usb() {
    for transports in [0u8, 0x04, 0x80, TRANSPORT_USB | 0x04] {
        let mut run = Run::new(InfoSpec::pin_key());
        let info = run.info();
        let exchange = run
            .token(&info, UvPath::Pin, Permission::MakeCredential)
            .unwrap();
        let slot = SlotId::new([1; 16]);
        let (request, pending) = exchange
            .credential(UvSetting::On, RP, slot, &mut run.rng)
            .unwrap();
        let answer = run.send(&request);
        assert_eq!(
            pending.finish(&answer, transports),
            Err(FidoError::BadTransports)
        );
    }
}

#[test]
fn making_the_auth_param_wipes_the_token_before_encoding() {
    let mut run = Run::new(InfoSpec::pin_key());
    let info = run.info();
    let exchange = run
        .token(&info, UvPath::Pin, Permission::MakeCredential)
        .unwrap();
    let mut token = exchange.into_parts().unwrap().token.unwrap();
    let hook = token.record_on_drop();
    let _param = token.authenticate(&[0; crate::ctap::HASH_LEN]);
    let snapshot = hook.lock().unwrap().take().expect("wipe before encoding");
    assert_eq!(snapshot.bytes, vec![0; crate::proto::KEY_LEN]);
}

#[test]
fn tokenless_enrollment_cannot_discard_a_request_for_uv() {
    let bare = InfoSpec::pin_key().option("clientPin", Some(false));
    let mut run = Run::new(bare);
    assert_eq!(run.enroll(UvSetting::On), Err(FidoError::NoUvPath));
    assert_eq!(run.log.len(), 1, "only getInfo");
    assert!(run.rng.log().is_empty());
}
