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
