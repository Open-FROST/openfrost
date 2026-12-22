//! Unit tests of the small parts: COSE keys, authenticator data, salt1, RP ids, requests and
//! status codes.

use ofw_keyslot::{Salt, SlotId, StoreId};

use crate::auth_data::{AuthData, FLAG_AT, FLAG_ED};
use crate::cbor::{decode, CborError, Encoder};
use crate::cose::{self, ALG_ES256, ALG_KEY_AGREEMENT};
use crate::ctap::{
    Request, RpId, ERR_NO_CREDENTIALS, ERR_PIN_AUTH_BLOCKED, ERR_PIN_AUTH_INVALID, ERR_PIN_BLOCKED,
    ERR_PIN_INVALID, ERR_UV_BLOCKED, ERR_UV_INVALID,
};
use crate::error::{FidoError, Status};
use crate::info::PinRetries;
use crate::salt::Salt1;
use crate::testing::hex;
use crate::wipe::test_hooks;

fn cose_map(kty: i64, alg: i64, crv: i64, x: &[u8], y: &[u8]) -> Vec<u8> {
    let mut enc = Encoder::bare();
    enc.map(5).int(1).int(kty).int(3).int(alg).int(-1).int(crv);
    enc.int(-2).bytes(x).int(-3).bytes(y);
    enc.finish()
}

fn point() -> [u8; 65] {
    cose::sec1(&crate::testing::public_key(
        &p256::SecretKey::from_slice(&[3; 32]).unwrap(),
    ))
}

#[test]
fn cose_keys_round_trip_and_refuse_wrong_labels_lengths_and_points() {
    let p = point();
    let good = cose_map(2, -25, 1, &p[1..33], &p[33..]);
    let mut enc = Encoder::bare();
    cose::encode(&mut enc, &p, ALG_KEY_AGREEMENT);
    assert_eq!(enc.finish(), good, "encoding matches the canonical form");
    let parsed = cose::parse_p256(&decode(&good).unwrap(), ALG_KEY_AGREEMENT).unwrap();
    assert_eq!(cose::sec1(&parsed), p);
    for bad in [
        cose_map(1, -25, 1, &p[1..33], &p[33..]),
        cose_map(2, -7, 1, &p[1..33], &p[33..]),
        cose_map(2, -25, 2, &p[1..33], &p[33..]),
        cose_map(2, -25, 1, &p[2..33], &p[33..]),
        cose_map(2, -25, 1, &p[1..33], &p[34..]),
        cose_map(2, -25, 1, &[0; 32], &[0; 32]),
        cose_map(2, -25, 1, &p[1..33], &[0x55; 32]),
    ] {
        assert!(cose::parse_p256(&decode(&bad).unwrap(), ALG_KEY_AGREEMENT).is_none());
    }
    let es256 = cose_map(2, -7, 1, &p[1..33], &p[33..]);
    assert!(cose::parse_p256(&decode(&es256).unwrap(), ALG_ES256).is_some());
    assert!(cose::parse_p256(&decode(&hex("a0")).unwrap(), ALG_ES256).is_none());
}

fn auth(flags: u8, tail: &[u8]) -> Vec<u8> {
    let mut out = vec![0x11; 32];
    out.push(flags);
    out.extend_from_slice(&[0, 0, 0, 9]);
    out.extend_from_slice(tail);
    out
}

#[test]
fn authenticator_data_parts_follow_their_flags() {
    let plain = auth(0x01, &[]);
    let parsed = AuthData::parse(&plain).unwrap();
    assert!(parsed.attested.is_none() && parsed.extensions.is_none());
    assert_eq!(
        AuthData::parse(&plain[..36]).unwrap_err(),
        FidoError::Malformed("authData")
    );
    assert_eq!(
        AuthData::parse(&auth(0x01, &[0xa0])).unwrap_err(),
        FidoError::Malformed("authData"),
        "bytes after the last part"
    );
    assert_eq!(
        AuthData::parse(&auth(FLAG_ED, &[0x80])).unwrap_err(),
        FidoError::Malformed("extensions")
    );
    assert_eq!(
        AuthData::parse(&auth(FLAG_ED, &hex("a0 00"))).unwrap_err(),
        FidoError::Cbor(CborError::TrailingBytes)
    );
    let with_ext = auth(FLAG_ED, &hex("a0"));
    let ext = AuthData::parse(&with_ext).unwrap();
    assert!(ext.extensions.is_some());
}

fn attested(id_len: u16, id: &[u8], key: &[u8]) -> Vec<u8> {
    let mut tail = vec![0xaa; 16];
    tail.extend_from_slice(&id_len.to_be_bytes());
    tail.extend_from_slice(id);
    tail.extend_from_slice(key);
    auth(FLAG_AT, &tail)
}

#[test]
fn attested_credential_data_needs_an_id_of_1_to_1023_bytes_and_one_cbor_key() {
    let p = point();
    let key = cose_map(2, -7, 1, &p[1..33], &p[33..]);
    let good = attested(3, &[1, 2, 3], &key);
    let parsed = AuthData::parse(&good).unwrap();
    let at = parsed.attested.unwrap();
    assert_eq!(
        (at.aaguid, at.credential_id),
        ([0xaa; 16], &[1u8, 2, 3][..])
    );
    assert_eq!(
        AuthData::parse(&attested(0, &[], &key)).unwrap_err(),
        FidoError::BadCredentialId
    );
    assert_eq!(
        AuthData::parse(&attested(1024, &[0; 1024], &key)).unwrap_err(),
        FidoError::BadCredentialId
    );
}

#[test]
fn attested_credential_data_refuses_missing_and_truncated_keys() {
    let p = point();
    let key = cose_map(2, -7, 1, &p[1..33], &p[33..]);
    assert_eq!(
        AuthData::parse(&attested(9, &[1, 2, 3], &[])).unwrap_err(),
        FidoError::Malformed("attestedCredentialData")
    );
    assert_eq!(
        AuthData::parse(&auth(FLAG_AT, &[0; 17])).unwrap_err(),
        FidoError::Malformed("attestedCredentialData")
    );
    assert_eq!(
        AuthData::parse(&attested(3, &[1, 2, 3], &key[..10])).unwrap_err(),
        FidoError::Cbor(CborError::Truncated)
    );
}

#[test]
fn salt1_hashes_the_label_the_ids_and_the_salt() {
    // salt1 = SHA-256("openfrost/keyslot/v1/fido-salt" || 0x00 || store_id || slot_id || salt).
    // vectors::primitives checks its bytes against the fixed vectors.
    test_hooks::take();
    let mut salt = Salt1::derive(
        StoreId::new([1; 16]),
        SlotId::new([2; 16]),
        Salt::new([3; 32]),
    );
    // The hash state ends equal to salt1, so its guard must wipe it.
    assert_eq!(test_hooks::take(), vec![("Salt1Sha256", true)]);
    let other = Salt1::derive(
        StoreId::new([1; 16]),
        SlotId::new([2; 16]),
        Salt::new([4; 32]),
    );
    assert_ne!(salt.as_bytes(), other.as_bytes());
    assert_eq!(format!("{salt:?}"), "Salt1(..)");
    let hook = salt.record_on_drop();
    drop(salt);
    assert_eq!(hook.lock().unwrap().take().unwrap().bytes, vec![0; 32]);
}

#[test]
fn rp_ids_are_fixed_and_hashed_with_sha256() {
    assert_eq!(RpId::Signer.as_str(), "openfrost:signer");
    assert_eq!(RpId::Wallet.as_str(), "openfrost:wallet");
    assert_ne!(RpId::Signer.hash(), RpId::Wallet.hash());
}

#[test]
fn requests_show_only_their_command_and_length() {
    let request = Request::new(vec![0x06, 0xa0]);
    assert_eq!(format!("{request:?}"), "Request(command 0x06, 2 bytes)");
    assert_eq!(request.clone().within(2), Ok(request.clone()));
    assert_eq!(request.within(1), Err(FidoError::RequestTooLarge));
}

#[test]
fn names_every_status_the_app_branches_on() {
    // CTAP 2.1 section 8.2: the codes that design 24's error rules name. Each literal pins its
    // constant to the spec.
    let cases = [
        (ERR_NO_CREDENTIALS, 0x2e, Status::NoCredentials),
        (ERR_PIN_INVALID, 0x31, Status::PinInvalid),
        (ERR_PIN_BLOCKED, 0x32, Status::PinBlocked),
        (ERR_PIN_AUTH_INVALID, 0x33, Status::PinAuthInvalid),
        (ERR_PIN_AUTH_BLOCKED, 0x34, Status::PinAuthBlocked),
        (ERR_UV_BLOCKED, 0x3c, Status::UvBlocked),
        (ERR_UV_INVALID, 0x3f, Status::UvInvalid),
    ];
    for (constant, code, status) in cases {
        assert_eq!(constant, code, "{code:#04x}");
        assert_eq!(Status::from_code(code), status, "{code:#04x}");
        let answer = PinRetries::parse(&[code]);
        assert_eq!(answer, Err(FidoError::Status(status)), "{code:#04x}");
    }
    assert_eq!(Status::from_code(0x01), Status::Other(0x01));
}
