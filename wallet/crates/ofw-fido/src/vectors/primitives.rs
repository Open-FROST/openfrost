//! Protocol 2, salt1, canonical CBOR and the published examples.

use ofw_keyslot::{Salt, SlotId, StoreId};
use p256::PublicKey;

use super::{cases, Case};
use crate::auth_data::AuthData;
use crate::cbor::decode;
use crate::cose::{self, ALG_KEY_AGREEMENT};
use crate::ctap::{self, RpId};
use crate::pin::FidoPin;
use crate::proto::{self, PlatformKey, SharedSecret};
use crate::salt::Salt1;

const PROTOCOL2: &str = include_str!("../../tests/vectors/protocol2.txt");
const SALT1: &str = include_str!("../../tests/vectors/salt1.txt");
const CBOR: &str = include_str!("../../tests/vectors/cbor.txt");
const EXAMPLES: &str = include_str!("../../tests/vectors/examples.txt");

#[test]
fn protocol_two_matches_the_independent_script() {
    for case in cases(PROTOCOL2) {
        let platform = PlatformKey::fixed(&case.hex("platform_sk"));
        let key = PublicKey::from_sec1_bytes(&case.hex("key_pk")).unwrap();
        let (shared, public) = SharedSecret::agree(&platform, &key);
        assert_eq!(cose::sec1(&public).to_vec(), case.hex("platform_pk"));
        assert_eq!(shared.bytes(), case.hex("shared"), "{}", case.name);
        assert_eq!(
            SharedSecret::from_z(&case.hex("z")).bytes(),
            case.hex("shared")
        );

        check_pin_and_token(&case, &shared);
        check_hmac_secret(&case, &shared);
    }
}

fn check_pin_and_token(case: &Case, shared: &SharedSecret) {
    let hash = FidoPin::from_bytes(&case.hex("pin"))
        .unwrap()
        .left_hash()
        .unwrap();
    assert_eq!(hash.as_bytes(), case.hex("pin_hash"));
    let pin_hash_enc = shared.encrypt_with_iv(&case.arr("iv_pin"), hash.as_bytes());
    assert_eq!(pin_hash_enc, case.hex("pin_hash_enc"));

    let mut token = [0u8; 32];
    shared
        .decrypt(&case.hex("token_enc"), &mut token, "token")
        .unwrap();
    assert_eq!(token, case.arr::<32>("token"));
    let param = proto::authenticate(&token, &case.hex("client_data_hash"));
    assert_eq!(param, case.arr::<32>("pin_uv_auth_param"));
}

fn check_hmac_secret(case: &Case, shared: &SharedSecret) {
    let salt1 = Salt1::derive(
        StoreId::new(case.arr("store_id")),
        SlotId::new(case.arr("slot_id")),
        Salt::new(case.arr("salt")),
    );
    assert_eq!(salt1.as_bytes(), case.hex("salt1"));
    let salt_enc = shared.encrypt_with_iv(&case.arr("iv_salt"), salt1.as_bytes());
    assert_eq!(salt_enc, case.hex("salt_enc"));
    assert_eq!(shared.authenticate(&salt_enc), case.arr::<32>("salt_auth"));

    let mut output = [0u8; 32];
    shared
        .decrypt(&case.hex("output_enc"), &mut output, "output")
        .unwrap();
    assert_eq!(output, case.arr::<32>("output"));
}

#[test]
fn salt1_matches_the_independent_script() {
    for case in cases(SALT1) {
        let salt1 = Salt1::derive(
            StoreId::new(case.arr("store_id")),
            SlotId::new(case.arr("slot_id")),
            Salt::new(case.arr("salt")),
        );
        assert_eq!(salt1.as_bytes(), case.hex("salt1"), "{}", case.name);
    }
}

#[test]
fn the_decoder_gives_each_cases_expected_result() {
    for case in cases(CBOR) {
        let got = match decode(&case.hex("cbor")) {
            Ok(_) => "ok".to_string(),
            Err(error) => format!("{error:?}"),
        };
        assert_eq!(got, case.raw("expect"), "{}", case.name);
    }
}

#[test]
fn the_published_examples_decode_under_the_strict_rules() {
    let examples = cases(EXAMPLES);
    let sample = examples[0].hex("cbor");
    let value = decode(&sample).unwrap();
    let map = value.as_map().unwrap();
    let input = map.int(4).unwrap().as_map().unwrap();
    let hmac = input.text("hmac-secret").unwrap().as_map().unwrap();
    assert!(cose::parse_p256(hmac.int(1).unwrap(), ALG_KEY_AGREEMENT).is_some());
    assert_eq!(hmac.int(2).unwrap().as_bytes().unwrap().len(), 64);

    let response = examples[1].hex("response");
    let body = ctap::response_map(&response).unwrap();
    let top = ctap::top(&body);
    let auth = AuthData::parse(top.int(2).unwrap().as_bytes().unwrap()).unwrap();
    assert_eq!(auth.flags, 0x01);
    assert!(auth.attested.is_none() && auth.extensions.is_none());
    assert_ne!(auth.rp_id_hash, RpId::Signer.hash());
    let signature = top.int(3).unwrap().as_bytes().unwrap();
    assert!(p256::ecdsa::Signature::from_der(signature).is_ok());
}
