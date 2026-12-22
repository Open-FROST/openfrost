use ofw_keyslot::FidoUv;

use super::{entry, parse, FidoError, Info, InfoSpec, Status, UvPath};
use crate::tests_flows::{Run, PIN, RP};
use crate::{FidoPin, Permission, UvSetting};

fn needs_change() -> InfoSpec {
    let mut spec = InfoSpec::pin_key();
    spec.force_pin_change = Some(true);
    spec
}

#[test]
fn pin_only_key_needs_a_change_before_verification() {
    let info = parse(&needs_change()).unwrap();
    assert!(!info.pin_path_usable());
    assert!(!info.offers_uv_on());
    assert!(info.force_pin_change());
    let error = FidoError::PinChangeRequired;
    assert_eq!(info.creation_path(), Err(error));
    assert_eq!(error.to_string(), "Change this security key's PIN first");
    assert_eq!(info.check_entry(&entry(FidoUv::Pin), RP), Err(error));
    assert_eq!(info.check_entry(&entry(FidoUv::BuiltIn), RP), Err(error));
    assert_eq!(info.check_entry(&entry(FidoUv::Off), RP), Ok(()));
}

#[test]
fn builtin_verification_still_works_during_a_required_pin_change() {
    let mut run = Run::new(needs_change().option("uv", Some(true)));
    let info = run.info();
    assert_eq!(info.creation_path(), Ok(Some(UvPath::BuiltIn)));
    assert!(!info.pin_path_usable());
    assert_eq!(
        info.check_entry(&entry(FidoUv::Pin), RP),
        Err(FidoError::PinChangeRequired)
    );
    assert_eq!(info.check_entry(&entry(FidoUv::BuiltIn), RP), Ok(()));
    assert_eq!(run.enroll(UvSetting::On).unwrap().uv, FidoUv::BuiltIn);
}

#[test]
fn the_pin_token_request_stops_before_drawing_an_iv() {
    let mut run = Run::new(needs_change());
    let info = run.info();
    let exchange = run.exchange(&info).unwrap();
    let count = run.rng.log().len();
    let pin = FidoPin::from_bytes(PIN).unwrap();
    let error = exchange
        .pin_token_request(&pin, Permission::GetAssertion, RP, &mut run.rng)
        .unwrap_err();
    assert_eq!(error.to_string(), "Change this security key's PIN first");
    assert_eq!(run.rng.log().len(), count);
}

#[test]
fn force_pin_change_needs_a_boolean_and_defaults_to_false() {
    let mut spec = InfoSpec::pin_key();
    assert!(parse(&spec).unwrap().pin_path_usable());
    spec.force_pin_change = Some(false);
    assert!(parse(&spec).unwrap().pin_path_usable());
    let mut wrong = spec.encode();
    *wrong.last_mut().unwrap() = 1;
    assert_eq!(
        Info::parse(&wrong),
        Err(FidoError::Malformed("forcePINChange"))
    );
}

#[test]
fn names_the_pin_policy_status() {
    assert_eq!(Status::from_code(0x37), Status::PinPolicyViolation);
    assert_eq!(
        Info::parse(&[0x37]),
        Err(FidoError::Status(Status::PinPolicyViolation))
    );
}

#[test]
fn independent_pin_restrictions_take_precedence_over_a_pin_change() {
    for spec in [
        needs_change().option("noMcGaPermissionsWithClientPin", Some(true)),
        needs_change().option("pinUvAuthToken", None),
        needs_change().option("clientPin", Some(false)),
    ] {
        let info = parse(&spec).unwrap();
        assert!(info.force_pin_change());
        for uv in [FidoUv::Pin, FidoUv::BuiltIn] {
            assert_eq!(info.check_entry(&entry(uv), RP), Err(FidoError::NoUvPath));
        }
        let mut run = Run::new(spec);
        let exchange = run.exchange(&info).unwrap();
        let pin = FidoPin::from_bytes(PIN).unwrap();
        let error = exchange
            .pin_token_request(&pin, Permission::GetAssertion, RP, &mut run.rng)
            .unwrap_err();
        assert_eq!(error, FidoError::NoUvPath);
    }
}

#[test]
fn independent_pin_restrictions_preserve_the_creation_policy() {
    let spec = needs_change().option("noMcGaPermissionsWithClientPin", Some(true));
    assert_eq!(parse(&spec).unwrap().creation_path(), Ok(None));
    let required = spec.option("makeCredUvNotRqd", None);
    assert_eq!(
        parse(&required).unwrap().creation_path(),
        Err(FidoError::CannotEnroll)
    );
    let bio = required.option("uv", Some(true));
    assert_eq!(
        parse(&bio).unwrap().creation_path(),
        Ok(Some(UvPath::BuiltIn))
    );
}

#[test]
fn message_size_must_fit_the_platform_without_saturating() {
    let mut spec = InfoSpec::pin_key();
    let boundary = u64::from(u32::MAX);
    for size in [boundary, boundary + 1, u64::MAX] {
        spec.max_msg_size = Some(size);
        let reported = parse(&spec).map(|info| info.max_msg_size() as u64);
        if size <= usize::MAX as u64 {
            assert_eq!(reported, Ok(size));
        } else {
            assert_eq!(reported, Err(FidoError::Malformed("maxMsgSize")));
        }
    }
}
