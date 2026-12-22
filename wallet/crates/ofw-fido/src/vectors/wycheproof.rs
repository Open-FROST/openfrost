//! Wycheproof's P-256 ECDH cases through the key-agreement check, and its ECDSA P-256 SHA-256
//! cases through the assertion's signature check.

use super::cases;
use crate::assertion::verify_es256;
use crate::cbor::Encoder;
use crate::cose::credential_key;
use crate::error::FidoError;
use crate::exchange::Exchange;
use crate::proto::SharedSecret;
use crate::testing::{ok, InfoSpec, ScriptedEntropy};
use crate::{Draw, Info};

const ECDH: &str = include_str!("../../tests/vectors/wycheproof_ecdh.txt");
const ECDSA: &str = include_str!("../../tests/vectors/wycheproof_ecdsa.txt");

/// A `getKeyAgreement` answer that carries the case's point.
fn key_agreement(x: &[u8], y: &[u8]) -> Vec<u8> {
    let mut enc = Encoder::bare();
    enc.map(1)
        .int(1)
        .map(5)
        .int(1)
        .int(2)
        .int(3)
        .int(-25)
        .int(-1)
        .int(1);
    enc.int(-2).bytes(x).int(-3).bytes(y);
    ok(enc.finish())
}

#[test]
fn ecdh_cases_pass_or_fail_the_key_agreement_check() {
    let info = Info::parse(&InfoSpec::pin_key().encode()).unwrap();
    let (mut valid, mut invalid) = (0, 0);
    for case in cases(ECDH) {
        let answer = key_agreement(&case.hex("x"), &case.hex("y"));
        let mut rng = ScriptedEntropy::new();
        if case.raw("result") == "invalid" {
            let error = Exchange::begin(&info, &answer, &mut rng).unwrap_err();
            assert_eq!(error, FidoError::BadKeyAgreement, "{}", case.name);
            assert!(rng.log().is_empty(), "{}", case.name);
            invalid += 1;
            continue;
        }
        rng.queue(Draw::FidoKeyAgreement, case.hex("private"));
        let exchange = Exchange::begin(&info, &answer, &mut rng).unwrap();
        assert_eq!(rng.log().len(), 1, "{} takes the first draw", case.name);
        let want = SharedSecret::from_z(&case.hex("shared"));
        assert_eq!(exchange.shared().bytes(), want.bytes(), "{}", case.name);
        valid += 1;
    }
    assert!(valid > 0 && invalid > 0);
}

#[test]
fn ecdsa_cases_pass_or_fail_the_signature_check() {
    let (mut valid, mut invalid) = (0, 0);
    for case in cases(ECDSA) {
        let key = credential_key(&case.arr("public")).unwrap();
        let result = verify_es256(&key, &[&case.hex("msg")], &case.hex("sig"));
        match case.raw("result") {
            "valid" => {
                assert_eq!(result, Ok(()), "{}", case.name);
                valid += 1;
            }
            _ => {
                assert_eq!(result, Err(FidoError::BadSignature), "{}", case.name);
                invalid += 1;
            }
        }
    }
    assert!(valid > 0 && invalid > 0);
}
