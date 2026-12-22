mod policy;

use ofw_keyslot::{FidoUv, SecurityKeyParams, TRANSPORT_NFC};

use super::{Info, UvPath};
use crate::cbor::CborError;
use crate::ctap::{DEFAULT_MAX_MSG_SIZE, ERR_PIN_INVALID, MAX_RESPONSE_LEN, STATUS_OK};
use crate::error::{FidoError, Status};
use crate::testing::{hex, ok, InfoSpec};
use crate::tests_flows::RP;

fn parse(spec: &InfoSpec) -> Result<Info, FidoError> {
    Info::parse(&spec.encode())
}

fn entry(uv: FidoUv) -> SecurityKeyParams {
    let key = p256::SecretKey::from_slice(&[3; 32]).unwrap();
    SecurityKeyParams {
        uv,
        transports: TRANSPORT_NFC,
        aaguid: [0; 16],
        credential_pk: crate::cose::sec1(&crate::testing::public_key(&key)),
        credential_id: vec![1],
    }
}

#[test]
fn the_request_is_the_bare_command_byte() {
    assert_eq!(Info::request().as_bytes(), &[0x04]);
}

#[test]
fn accepts_a_fido_2_1_key_with_protocol_two_and_both_extensions() {
    let info = parse(&InfoSpec::pin_key()).unwrap();
    assert_eq!(info.aaguid(), [0xee; 16]);
    assert_eq!(info.max_msg_size(), 1200);
    assert!(info.pin_path_usable());
    assert!(!info.builtin_path_usable());
    assert!(info.lists_rk());
}

#[test]
fn refuses_keys_outside_the_profile_with_a_reason() {
    let mut spec = InfoSpec::pin_key();
    spec.versions = vec!["FIDO_2_0", "FIDO_2_1_PRE"];
    assert_eq!(parse(&spec), Err(FidoError::NotFido21));

    let mut spec = InfoSpec::pin_key();
    spec.protocols = Some(vec![1]);
    assert_eq!(parse(&spec), Err(FidoError::NoProtocolTwo));
    spec.protocols = None;
    assert_eq!(parse(&spec), Err(FidoError::NoProtocolTwo));

    let mut spec = InfoSpec::pin_key();
    spec.extensions = Some(vec!["credProtect"]);
    assert_eq!(parse(&spec), Err(FidoError::NoHmacSecret));
    spec.extensions = None;
    assert_eq!(parse(&spec), Err(FidoError::NoHmacSecret));
    spec.extensions = Some(vec!["hmac-secret"]);
    assert_eq!(parse(&spec), Err(FidoError::NoCredProtect));
}

#[test]
fn refuses_malformed_fields() {
    let mut spec = InfoSpec::pin_key();
    spec.aaguid = vec![0; 15];
    assert_eq!(parse(&spec), Err(FidoError::Malformed("aaguid")));
    // {1: "FIDO_2_1"}: versions must be an array.
    assert_eq!(
        Info::parse(&ok(hex("a101684649444f5f325f31"))),
        Err(FidoError::Malformed("versions"))
    );
    // options {"rk": 1}: every option this crate reads is a boolean.
    let body = hex(
        "a5 01 81 68 4649444f5f325f31 02 82 6b 6372656450726f74656374 6b 686d61632d736563726574
         03 50 00000000000000000000000000000000 04 a1 62 726b 01 06 81 02",
    );
    assert_eq!(Info::parse(&ok(body)), Err(FidoError::Malformed("options")));
}

#[test]
fn skips_an_unknown_option_of_any_type() {
    // options {"rk": true, "zz": 1}: the parser skips an option it doesn't read.
    let body = hex(
        "a5 01 81 68 4649444f5f325f31 02 82 6b 6372656450726f74656374 6b 686d61632d736563726574
         03 50 00000000000000000000000000000000 04 a2 62 726b f5 62 7a7a 01 06 81 02",
    );
    assert!(Info::parse(&ok(body)).unwrap().lists_rk());
    // options {"rk": true, "zz": {}}: a map value is skipped too.
    let body = hex(
        "a5 01 81 68 4649444f5f325f31 02 82 6b 6372656450726f74656374 6b 686d61632d736563726574
         03 50 00000000000000000000000000000000 04 a2 62 726b f5 62 7a7a a0 06 81 02",
    );
    assert!(Info::parse(&ok(body)).unwrap().lists_rk());
}

#[test]
fn reads_a_key_without_options_as_one_with_no_verification() {
    let mut bare = InfoSpec::pin_key();
    bare.options.clear();
    let info = parse(&bare).unwrap();
    assert!(!info.lists_rk() && !info.offers_uv_on() && info.offers_uv_off());
    assert_eq!(info.creation_path(), Ok(None));
}

fn parse_map(fields: &[&str]) -> Result<Info, FidoError> {
    let head = format!("{:02x}", 0xa0 + fields.len());
    Info::parse(&ok(hex(&format!("{head} {}", fields.join(" ")))))
}

#[test]
fn refuses_wrongly_typed_numbers_and_lists() {
    const VERSIONS: &str = "01 81 68 4649444f5f325f31";
    const EXTENSIONS: &str = "02 82 6b 6372656450726f74656374 6b 686d61632d736563726574";
    const AAGUID: &str = "03 50 00000000000000000000000000000000";
    const PROTOCOLS: &str = "06 81 02";
    let cases = [
        // maxMsgSize "1"
        (
            vec![VERSIONS, EXTENSIONS, AAGUID, "05 61 31", PROTOCOLS],
            "maxMsgSize",
        ),
        // extensions [1]
        (vec![VERSIONS, "02 81 01", AAGUID, PROTOCOLS], "extensions"),
    ];
    assert!(parse_map(&[VERSIONS, EXTENSIONS, AAGUID, PROTOCOLS]).is_ok());
    // A protocol number outside an array, a text item, or a bad item after a valid 2.
    for protocols in ["06 02", "06 81 61 32", "06 82 02 61 78"] {
        assert_eq!(
            parse_map(&[VERSIONS, EXTENSIONS, AAGUID, protocols]),
            Err(FidoError::Malformed("pinUvAuthProtocols"))
        );
    }
    for (fields, name) in cases {
        assert_eq!(
            parse_map(&fields),
            Err(FidoError::Malformed(name)),
            "{name}"
        );
    }
}

#[test]
fn refuses_error_statuses_long_answers_and_bad_cbor() {
    assert_eq!(
        Info::parse(&[ERR_PIN_INVALID]),
        Err(FidoError::Status(Status::PinInvalid))
    );
    assert_eq!(
        Info::parse(&[0x77]),
        Err(FidoError::Status(Status::Other(0x77)))
    );
    assert_eq!(Info::parse(&[]), Err(FidoError::Malformed("status")));
    assert_eq!(
        Info::parse(&[STATUS_OK]),
        Err(FidoError::Cbor(CborError::Truncated))
    );
    assert_eq!(
        Info::parse(&[0x00, 0x01]),
        Err(FidoError::Malformed("response"))
    );
    let mut long = InfoSpec::pin_key().encode();
    long.resize(MAX_RESPONSE_LEN + 1, 0);
    assert_eq!(Info::parse(&long), Err(FidoError::ResponseTooLong));
}

#[test]
fn defaults_the_message_limit_to_1024_bytes() {
    let mut spec = InfoSpec::pin_key();
    spec.max_msg_size = None;
    assert_eq!(parse(&spec).unwrap().max_msg_size(), DEFAULT_MAX_MSG_SIZE);
}

#[test]
fn reads_the_token_paths_from_the_options() {
    let pin = InfoSpec::pin_key();
    let no_token = pin.clone().option("pinUvAuthToken", None);
    assert!(!parse(&no_token).unwrap().pin_path_usable());
    let no_mc_ga = pin
        .clone()
        .option("noMcGaPermissionsWithClientPin", Some(true));
    assert!(!parse(&no_mc_ga).unwrap().pin_path_usable());
    let unset = pin.clone().option("clientPin", Some(false));
    assert!(!parse(&unset).unwrap().pin_path_usable());
    let bio = pin
        .clone()
        .option("clientPin", None)
        .option("uv", Some(true));
    let bio = parse(&bio).unwrap();
    assert!(bio.builtin_path_usable() && !bio.pin_path_usable());
}

#[test]
fn prefers_the_pin_path_for_creation() {
    let both = InfoSpec::pin_key().option("uv", Some(true));
    assert_eq!(parse(&both).unwrap().creation_path(), Ok(Some(UvPath::Pin)));
    let bio = both.option("clientPin", None);
    assert_eq!(
        parse(&bio).unwrap().creation_path(),
        Ok(Some(UvPath::BuiltIn))
    );
}

#[test]
fn allows_tokenless_creation_only_where_design_24_says() {
    let bare = InfoSpec::pin_key()
        .option("clientPin", Some(false))
        .option("makeCredUvNotRqd", None);
    assert_eq!(parse(&bare).unwrap().creation_path(), Ok(None));
    let always = bare.clone().option("alwaysUv", Some(true));
    assert_eq!(
        parse(&always).unwrap().creation_path(),
        Err(FidoError::CannotEnroll)
    );
    // A PIN is set, but the key won't grant mc or ga through the PIN.
    let unusable = InfoSpec::pin_key()
        .option("noMcGaPermissionsWithClientPin", Some(true))
        .option("makeCredUvNotRqd", None);
    assert_eq!(
        parse(&unusable).unwrap().creation_path(),
        Err(FidoError::CannotEnroll)
    );
    let allowed = unusable.option("makeCredUvNotRqd", Some(true));
    assert_eq!(parse(&allowed).unwrap().creation_path(), Ok(None));
}

#[test]
fn checks_an_entry_before_unlock() {
    let pin = parse(&InfoSpec::pin_key()).unwrap();
    assert_eq!(pin.check_entry(&entry(FidoUv::Off), RP), Ok(()));
    assert_eq!(pin.check_entry(&entry(FidoUv::Pin), RP), Ok(()));
    assert_eq!(pin.check_entry(&entry(FidoUv::BuiltIn), RP), Ok(()));
    let always = parse(&InfoSpec::pin_key().option("alwaysUv", Some(true))).unwrap();
    assert_eq!(
        always.check_entry(&entry(FidoUv::Off), RP),
        Err(FidoError::AlwaysUv)
    );
    assert!(!always.offers_uv_off());
    let none = parse(&InfoSpec::pin_key().option("clientPin", Some(false))).unwrap();
    assert_eq!(
        none.check_entry(&entry(FidoUv::Pin), RP),
        Err(FidoError::NoUvPath)
    );
    assert!(!none.offers_uv_on());
}

#[test]
fn only_a_builtin_entry_can_use_a_builtin_only_key_for_uv() {
    let builtin_only = InfoSpec::pin_key()
        .option("noMcGaPermissionsWithClientPin", Some(true))
        .option("uv", Some(true));
    let builtin_only = parse(&builtin_only).unwrap();
    assert_eq!(
        builtin_only.check_entry(&entry(FidoUv::Pin), RP),
        Err(FidoError::NoUvPath)
    );
    assert_eq!(
        builtin_only.check_entry(&entry(FidoUv::BuiltIn), RP),
        Ok(())
    );
}

#[test]
fn checks_the_entrys_credential_before_any_token() {
    let info = parse(&InfoSpec::pin_key()).unwrap();
    for id in [Vec::new(), vec![1u8; 1024]] {
        let bad = SecurityKeyParams {
            credential_id: id,
            ..entry(FidoUv::Off)
        };
        assert_eq!(info.check_entry(&bad, RP), Err(FidoError::BadCredentialId));
    }
    let mut off_curve = entry(FidoUv::Off);
    off_curve.credential_pk[64] ^= 1;
    assert_eq!(
        info.check_entry(&off_curve, RP),
        Err(FidoError::BadCredentialKey)
    );
}

#[test]
fn every_client_pin_request_carries_protocol_two() {
    let info = parse(&InfoSpec::pin_key()).unwrap();
    assert_eq!(
        info.pin_retries_request().unwrap().as_bytes(),
        hex("06 a2 01 02 02 01")
    );
    assert_eq!(
        info.key_agreement_request().unwrap().as_bytes(),
        hex("06 a2 01 02 02 02")
    );
    let mut tiny = InfoSpec::pin_key();
    tiny.max_msg_size = Some(5);
    assert_eq!(
        parse(&tiny).unwrap().key_agreement_request(),
        Err(FidoError::RequestTooLarge)
    );
}
