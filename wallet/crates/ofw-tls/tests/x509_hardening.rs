//! Regression tests for X.509 DER structure checks, OID canonicality and pin parsing bounds.

#![forbid(unsafe_code)]

use ofw_tls::{CertPin, InvalidPinHex, PeerCert, PinKind, TlsError};

const ECDSA_SHA256_OID: &[u8] = &[0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x04, 0x03, 0x02];
const ECDSA_SHA384_OID: &[u8] = &[0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x04, 0x03, 0x03];
const EC_PUBKEY_OID: &[u8] = &[0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x02, 0x01];
const P256_OID: &[u8] = &[0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x03, 0x01, 0x07];
const DUMMY_SIG: &[u8] = &[0x00, 0x30, 0x06, 0x02, 0x01, 0x01, 0x02, 0x01, 0x01];

fn der_len(len: usize) -> Vec<u8> {
    if len < 0x80 {
        return vec![len as u8];
    }
    let bytes = len.to_be_bytes();
    let first = bytes
        .iter()
        .position(|&b| b != 0)
        .unwrap_or(bytes.len() - 1);
    let tail = &bytes[first..];
    let mut out = vec![0x80 | tail.len() as u8];
    out.extend_from_slice(tail);
    out
}

fn tlv(tag: u8, value: &[u8]) -> Vec<u8> {
    let mut out = vec![tag];
    out.extend_from_slice(&der_len(value.len()));
    out.extend_from_slice(value);
    out
}

fn seq(parts: &[Vec<u8>]) -> Vec<u8> {
    let body: Vec<u8> = parts.iter().flat_map(|p| p.iter().copied()).collect();
    tlv(0x30, &body)
}

fn sample_spki() -> Vec<u8> {
    let alg = seq(&[tlv(0x06, EC_PUBKEY_OID), tlv(0x06, P256_OID)]);
    let mut key = vec![0x00, 0x04];
    key.extend(1u8..=64);
    seq(&[alg, tlv(0x03, &key)])
}

fn build_cert(tbs_alg: Vec<u8>, outer_alg: Vec<u8>, tail: &[Vec<u8>]) -> Vec<u8> {
    let rdn = seq(&[tlv(0x06, &[0x55, 0x04, 0x03]), tlv(0x0C, b"test.example")]);
    let name = seq(&[tlv(0x31, &rdn)]);
    let validity = seq(&[tlv(0x17, b"250101000000Z"), tlv(0x17, b"260101000000Z")]);
    let mut fields = vec![
        tlv(0xA0, &tlv(0x02, &[2])),
        tlv(0x02, &[1]),
        tbs_alg,
        name.clone(),
        validity,
        name,
        sample_spki(),
    ];
    fields.extend(tail.iter().cloned());
    seq(&[seq(&fields), outer_alg, tlv(0x03, DUMMY_SIG)])
}

fn assert_malformed(der: &[u8]) {
    assert!(matches!(
        PeerCert::from_der(der),
        Err(TlsError::MalformedCertificate)
    ));
}

#[test]
fn rejects_mismatched_outer_and_tbs_signature_algorithm() {
    let sha256 = seq(&[tlv(0x06, ECDSA_SHA256_OID)]);
    let sha384 = seq(&[tlv(0x06, ECDSA_SHA384_OID)]);
    let with_null = seq(&[tlv(0x06, ECDSA_SHA256_OID), tlv(0x05, &[])]);
    assert!(PeerCert::from_der(&build_cert(sha256.clone(), sha256.clone(), &[])).is_ok());
    assert_malformed(&build_cert(sha256.clone(), sha384, &[]));
    assert_malformed(&build_cert(sha256, with_null, &[]));
}

fn ext_tail(entries: &[Vec<u8>]) -> Vec<u8> {
    tlv(0xA3, &seq(entries))
}

#[test]
fn rejects_empty_and_malformed_extensions_and_accepts_valid_extension() {
    let alg = seq(&[tlv(0x06, ECDSA_SHA256_OID)]);
    let oid = tlv(0x06, &[0x55, 0x1D, 0x13]);
    let val = tlv(0x04, &seq(&[]));
    let ok = ext_tail(&[seq(&[oid.clone(), tlv(0x01, &[0xFF]), val.clone()])]);
    assert!(PeerCert::from_der(&build_cert(alg.clone(), alg.clone(), &[ok])).is_ok());

    let bad_tails = [
        ext_tail(&[]),
        ext_tail(&[seq(&[oid.clone(), tlv(0x01, &[0x00]), val.clone()])]),
        ext_tail(&[seq(&[oid.clone(), tlv(0x01, &[0x01]), val])]),
        ext_tail(&[seq(&[oid])]),
    ];
    for bad in bad_tails {
        assert_malformed(&build_cert(alg.clone(), alg.clone(), &[bad]));
    }
}

#[test]
fn validates_canonical_der_oid_subidentifiers() {
    let valid_mid_0x80 = seq(&[tlv(0x06, &[0x2A, 0x81, 0x80, 0x00])]);
    assert!(PeerCert::from_der(&build_cert(valid_mid_0x80.clone(), valid_mid_0x80, &[])).is_ok());

    let bad_oids: [&[u8]; 4] = [&[], &[0x2A, 0x86], &[0x80, 0x2A], &[0x2A, 0x80, 0x01]];
    for oid in bad_oids {
        let alg = seq(&[tlv(0x06, oid)]);
        assert_malformed(&build_cert(alg.clone(), alg, &[]));
    }
}

#[test]
fn validates_issuer_and_subject_unique_id_bit_strings() {
    let alg = seq(&[tlv(0x06, ECDSA_SHA256_OID)]);
    let ok = build_cert(
        alg.clone(),
        alg.clone(),
        &[tlv(0x81, &[0x00, 0xAA]), tlv(0x82, &[0x02, 0xFC])],
    );
    assert!(PeerCert::from_der(&ok).is_ok());

    let bad_tails = [
        tlv(0x81, &[]),
        tlv(0x81, &[0x08, 0x00]),
        tlv(0x81, &[0x01, 0xFF]),
        tlv(0x82, &[0x01]),
        tlv(0x82, &[0x03, 0x01]),
    ];
    for bad in bad_tails {
        assert_malformed(&build_cert(alg.clone(), alg.clone(), &[bad]));
    }
}

#[test]
fn pin_from_hex_rejects_oversized_input_before_decoding() {
    let oversized = "0".repeat(1024);
    assert_eq!(
        CertPin::from_hex(PinKind::LeafSha256, &oversized),
        Err(InvalidPinHex)
    );
}
