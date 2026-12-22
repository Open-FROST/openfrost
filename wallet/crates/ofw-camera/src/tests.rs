use super::*;

#[test]
fn only_an_explicit_request_can_prompt_for_an_undecided_permission() {
    for (raw, state) in [
        (0, Authorization::NotDetermined),
        (1, Authorization::Restricted),
        (2, Authorization::Denied),
        (3, Authorization::Authorized),
    ] {
        let mut asked = false;
        let status = authorization_from(raw);
        assert!(!asked);
        assert_eq!(status, Ok(state));
        let result = request_if_needed(status, || {
            asked = true;
            Ok(())
        });
        assert_eq!(result, Ok(state));
        assert_eq!(asked, raw == 0);
    }
}

#[test]
fn unknown_status_and_missing_usage_description_fail_closed() {
    let failure = request_if_needed(authorization_from(-1), || panic!("unexpected prompt"));
    assert_eq!(failure, Err(Error::Unavailable));
    let pending = Ok(Authorization::NotDetermined);
    assert_eq!(
        request_if_needed(pending, || Err(Error::MissingUsageDescription)),
        Err(Error::MissingUsageDescription)
    );
}

#[test]
fn device_names_and_identifiers_are_preserved() {
    for (raw, position) in [
        (0, Position::Unspecified),
        (1, Position::Back),
        (2, Position::Front),
        (99, Position::Unspecified),
    ] {
        let device = Device::from_bytes(b"usb-42", "校舎".as_bytes(), raw).unwrap();
        assert_eq!(device.id, "usb-42");
        assert_eq!(device.name, "校舎");
        assert_eq!(device.position, position);
    }
    assert!(Device::from_bytes(b"", b"camera", 0).is_none());
    assert!(Device::from_bytes(b"id", &[0xff], 1).is_none());
}

#[test]
fn missing_usage_description_blocks_start_before_checking_access() {
    let result = preflight(false, || panic!("unexpected authorization query"));
    assert_eq!(result, Err(Error::MissingUsageDescription));
    assert_eq!(preflight(true, || Ok(Authorization::Authorized)), Ok(()));
    assert_eq!(
        preflight(true, || Ok(Authorization::Denied)),
        Err(Error::Permission(Authorization::Denied))
    );
}
