use super::{salt1, Run};
use crate::testing::InfoSpec;
use crate::{FidoError, Permission, Status, UvPath, UvSetting};

#[test]
fn pin_unlock_stops_before_key_agreement_when_blocked() {
    let mut run = Run::new(InfoSpec::pin_key());
    let entry = run.enroll(UvSetting::On).unwrap();
    run.key.retries = 0;
    let sent = run.log.len();
    let draws = run.rng.log().len();
    let result = run.unlock(&entry, Some(UvPath::Pin), &salt1());
    assert!(matches!(result, Err(FidoError::Status(Status::PinBlocked))));
    assert_eq!(run.log.len() - sent, 2, "only getInfo and getPINRetries");
    assert_eq!(draws, run.rng.log().len());
}

#[test]
fn pin_unlock_reads_the_retry_counter_even_when_tries_remain() {
    let mut run = Run::new(InfoSpec::pin_key());
    let entry = run.enroll(UvSetting::On).unwrap();
    let request = run.info().pin_retries_request().unwrap();
    let sent = run.log.len();
    run.unlocked(&entry, Some(UvPath::Pin), &salt1());
    assert_eq!(run.log[sent + 1].0, request.as_bytes());
}

#[test]
fn pin_unlock_cannot_get_a_token_from_a_blocked_key() {
    let mut run = Run::new(InfoSpec::pin_key());
    run.key.retries = 0;
    let info = run.info();
    let result = run.token(&info, UvPath::Pin, Permission::GetAssertion);
    assert_eq!(result.unwrap_err(), FidoError::Status(Status::PinBlocked));
}

#[test]
fn pin_unlock_asks_before_the_last_try() {
    let mut run = Run::new(InfoSpec::pin_key());
    let entry = run.enroll(UvSetting::On).unwrap();
    run.key.retries = 1;
    let draws = run.rng.log().len();
    let pins = run.key.seen.pin_hashes.len();
    let declined = run.unlock(&entry, Some(UvPath::Pin), &salt1()).unwrap();
    assert!(declined.is_none());
    assert_eq!(draws, run.rng.log().len());
    assert_eq!(pins, run.key.seen.pin_hashes.len());
    assert_eq!(run.key.retries, 1);
    run.confirm_last_try = true;
    run.unlocked(&entry, Some(UvPath::Pin), &salt1());
    assert_eq!(pins + 1, run.key.seen.pin_hashes.len());
    assert!(!run.confirm_last_try);
    assert_eq!(run.key.retries, 8);
}

#[test]
fn pin_unlock_checks_retries_on_fallback_but_not_for_builtin_uv() {
    let mut run = Run::new(InfoSpec::pin_key().option("uv", Some(true)));
    let mut entry = run.enroll(UvSetting::On).unwrap();
    entry.uv = ofw_keyslot::FidoUv::BuiltIn;
    run.key.retries = 0;
    let result = run.unlock(&entry, Some(UvPath::Pin), &salt1());
    assert!(matches!(result, Err(FidoError::Status(Status::PinBlocked))));
    let retries = run.info().pin_retries_request().unwrap();
    let sent = run.log.len();
    run.unlocked(&entry, Some(UvPath::BuiltIn), &salt1());
    assert!(run.log[sent..]
        .iter()
        .all(|(req, _)| req != retries.as_bytes()));
}

#[test]
fn pin_unlock_respects_a_power_cycle_even_after_confirmation() {
    let reply = crate::testing::hex("00 a2 03 01 04 f5");
    assert_eq!(
        crate::testing::allow_pin(&reply, true),
        Err(FidoError::Status(Status::PinAuthBlocked))
    );
}
