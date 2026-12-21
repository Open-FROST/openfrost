use ofw_keyslot::FidoUv;

use super::{salt1, Run, RP};
use crate::testing::InfoSpec;
use crate::{FidoError, UvPath, UvSetting};

#[test]
fn oversized_unlock_stops_after_info_before_any_token_or_draw() {
    let mut spec = InfoSpec::pin_key();
    spec.max_msg_size = Some(1400);
    let mut run = Run::new(spec);
    run.key.credential_id = vec![4; 900];
    let entry = run.enroll(UvSetting::On).unwrap();
    run.key.info.max_msg_size = Some(1200);
    let draws = run.rng.log().len();
    let sent = run.log.len();
    let result = run.unlock(&entry, Some(UvPath::Pin), &salt1());
    assert_eq!(result.unwrap_err(), FidoError::RequestTooLarge);
    assert_eq!(run.log.len() - sent, 1, "only getInfo");
    assert_eq!(run.rng.log().len(), draws);
}

#[test]
fn entry_limit_includes_the_command_and_the_uv_fields() {
    let mut run = Run::new(InfoSpec::pin_key());
    let mut entry = run.enroll(UvSetting::On).unwrap();
    let size = crate::assertion::request_len(RP, entry.credential_id.len(), true);
    run.key.info.max_msg_size = Some(size as u64);
    assert_eq!(run.info().check_entry(&entry, RP), Ok(()));
    run.key.info.max_msg_size = Some((size - 1) as u64);
    let info = run.info();
    assert_eq!(
        info.check_entry(&entry, RP),
        Err(FidoError::RequestTooLarge)
    );
    entry.uv = FidoUv::Off;
    assert_eq!(info.check_entry(&entry, RP), Ok(()));
}

#[test]
fn enrollment_limit_stops_before_a_token_when_no_assertion_can_fit() {
    let mut spec = InfoSpec::pin_key();
    spec.max_msg_size = Some(250);
    let mut run = Run::new(spec);
    assert_eq!(run.enroll(UvSetting::On), Err(FidoError::RequestTooLarge));
    assert_eq!(run.log.len(), 1, "only getInfo");
    assert!(run.rng.log().is_empty());
}

#[test]
fn enrollment_limit_uses_the_chosen_uv_setting_and_the_smallest_id() {
    for (setting, uv) in [(UvSetting::On, true), (UvSetting::Off, false)] {
        let mut run = Run::new(InfoSpec::pin_key());
        run.key.credential_id = vec![1];
        let min = crate::assertion::request_len(RP, 1, uv) as u64;
        run.key.info.max_msg_size = Some(min - 1);
        assert_eq!(run.enroll(setting), Err(FidoError::RequestTooLarge));
        assert!(run.rng.log().is_empty());
        run.key.info.max_msg_size = Some(min);
        assert!(run.enroll(setting).is_ok());
    }
}

#[test]
fn enrollment_limit_applies_to_the_id_the_key_returns() {
    let mut run = Run::new(InfoSpec::pin_key());
    run.key.info.max_credential_id_length = Some(64);
    run.key.credential_id = vec![7; 64];
    assert!(run.enroll(UvSetting::On).is_ok());
    run.key.credential_id.push(7);
    assert_eq!(run.enroll(UvSetting::On), Err(FidoError::BadCredentialId));
}

#[test]
fn credential_limit_stops_unlock_before_a_token() {
    let mut run = Run::new(InfoSpec::pin_key());
    let entry = run.enroll(UvSetting::On).unwrap();
    let len = entry.credential_id.len() as u64;
    run.key.info.max_credential_id_length = Some(len);
    assert_eq!(run.info().check_entry(&entry, RP), Ok(()));
    run.key.info.max_credential_id_length = Some(len - 1);
    let draws = run.rng.log().len();
    let sent = run.log.len();
    let result = run.unlock(&entry, Some(UvPath::Pin), &salt1());
    assert!(matches!(result, Err(FidoError::BadCredentialId)));
    assert_eq!(run.log.len() - sent, 1);
    assert_eq!(run.rng.log().len(), draws);
}

#[test]
fn credential_limit_when_present_must_be_a_positive_integer() {
    let mut spec = InfoSpec::pin_key();
    assert!(crate::Info::parse(&spec.encode()).is_ok());
    spec.max_credential_id_length = Some(u64::MAX);
    assert!(crate::Info::parse(&spec.encode()).is_ok());
    spec.max_credential_id_length = Some(0);
    let mut reply = spec.encode();
    let error = Err(FidoError::Malformed("maxCredentialIdLength"));
    assert_eq!(crate::Info::parse(&reply), error);
    *reply.last_mut().unwrap() = 0xf5; // CBOR true
    assert_eq!(crate::Info::parse(&reply), error);
}

#[test]
fn tokenless_creation_also_checks_both_limits() {
    let bare = InfoSpec::pin_key().option("clientPin", Some(false));
    let mut run = Run::new(bare);
    run.key.info.max_msg_size = Some(200);
    assert_eq!(run.enroll(UvSetting::Off), Err(FidoError::RequestTooLarge));
    assert!(run.rng.log().is_empty());
    run.key.info.max_msg_size = None;
    run.key.info.max_credential_id_length = Some(1);
    assert_eq!(run.enroll(UvSetting::Off), Err(FidoError::BadCredentialId));
}
