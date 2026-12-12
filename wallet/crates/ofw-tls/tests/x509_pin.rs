//! These tests check strict DER X.509 parsing, SHA-256 pinning, pin storage and ALPN validation.

#![forbid(unsafe_code)]

use ofw_tls::{
    validate_alpn, CertPin, InvalidPinHex, MemoryPinStore, PeerCert, PinKind, PinStore, PinTarget,
    ServerName, Timeouts, TlsConfig, TlsError, TrustPolicy, MAX_CERT_DER_BYTES,
};

const KNOWN_LEAF_HEX: &str = "8f73fda80c9f3b95ab92bf2ee3a5f818b4ed20b240b5f7c68d0876f974f9c031";
const KNOWN_SPKI_HEX: &str = "1558b216d7bfd33d7775c455d60380d3a2cf61f1fd980e9a34838559062bd5de";
const ECDSA_SHA256_OID: &[u8] = &[0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x04, 0x03, 0x02];
const EC_PUBKEY_OID: &[u8] = &[0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x02, 0x01];
const P256_OID: &[u8] = &[0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x03, 0x01, 0x07];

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

fn sample_spki(seed: u8) -> Vec<u8> {
    let alg = seq(&[tlv(0x06, EC_PUBKEY_OID), tlv(0x06, P256_OID)]);
    let mut key = vec![0x00, 0x04];
    key.extend((1u8..=64).map(|idx| idx.wrapping_add(seed)));
    seq(&[alg, tlv(0x03, &key)])
}

const DUMMY_SIG: &[u8] = &[0x00, 0x30, 0x06, 0x02, 0x01, 0x01, 0x02, 0x01, 0x01];

fn build_cert(
    ver: Option<u8>,
    serial: u8,
    nb: Vec<u8>,
    na: Vec<u8>,
    spki: Vec<u8>,
    tail: Option<Vec<u8>>,
) -> Vec<u8> {
    let alg = seq(&[tlv(0x06, ECDSA_SHA256_OID)]);
    let rdn = seq(&[tlv(0x06, &[0x55, 0x04, 0x03]), tlv(0x0C, b"test.example")]);
    let name = seq(&[tlv(0x31, &rdn)]);
    let mut fields: Vec<Vec<u8>> = ver
        .into_iter()
        .map(|v| tlv(0xA0, &tlv(0x02, &[v])))
        .collect();
    fields.extend([
        tlv(0x02, &[serial]),
        alg.clone(),
        name.clone(),
        seq(&[nb, na]),
        name,
        spki,
    ]);
    fields.extend(tail);
    seq(&[seq(&fields), alg, tlv(0x03, DUMMY_SIG)])
}

fn cert_with_spki(ver: Option<u8>, spki: Vec<u8>, tail: Option<Vec<u8>>) -> Vec<u8> {
    let (nb, na) = (tlv(0x17, b"250101000000Z"), tlv(0x17, b"260101000000Z"));
    build_cert(ver, 1, nb, na, spki, tail)
}

fn cert_with_times(nb: Vec<u8>, na: Vec<u8>) -> Vec<u8> {
    build_cert(Some(2), 1, nb, na, sample_spki(0), None)
}

fn std_v3(serial: u8, seed: u8) -> Vec<u8> {
    build_cert(
        Some(2),
        serial,
        tlv(0x17, b"250101000000Z"),
        tlv(0x17, b"260101000000Z"),
        sample_spki(seed),
        None,
    )
}

fn assert_malformed(der: &[u8]) {
    assert!(matches!(
        PeerCert::from_der(der),
        Err(TlsError::MalformedCertificate)
    ));
}

#[test]
fn matches_known_x509_der_vector_and_precomputed_digests() {
    let der = std_v3(1, 0);
    let cert = PeerCert::from_der(&der).expect("valid v3 certificate");
    assert_eq!(cert.leaf_der(), der.as_slice());
    assert_eq!(cert.spki_der(), sample_spki(0).as_slice());
    assert_eq!(
        CertPin::from_cert(&cert, PinKind::LeafSha256).to_hex(),
        KNOWN_LEAF_HEX
    );
    assert_eq!(
        CertPin::from_cert(&cert, PinKind::SpkiSha256).to_hex(),
        KNOWN_SPKI_HEX
    );
    assert_eq!(cert.not_before(), 1_735_689_600);
    assert_eq!(cert.not_after(), 1_767_225_600);
}

#[test]
fn handles_v1_implicit_and_v3_versions_and_rejects_invalid_versions() {
    let basic_ext = seq(&[tlv(0x06, &[0x55, 0x1D, 0x13]), tlv(0x04, &seq(&[]))]);
    let ext = Some(tlv(0xA3, &seq(&[basic_ext])));
    assert!(PeerCert::from_der(&cert_with_spki(None, sample_spki(0), None)).is_ok());
    assert!(PeerCert::from_der(&cert_with_spki(Some(1), sample_spki(0), None)).is_ok());
    assert!(PeerCert::from_der(&cert_with_spki(Some(2), sample_spki(0), ext.clone())).is_ok());
    assert_malformed(&cert_with_spki(Some(0), sample_spki(0), None));
    assert_malformed(&cert_with_spki(None, sample_spki(0), ext));
    assert_malformed(&cert_with_spki(Some(3), sample_spki(0), None));
}

#[test]
fn checks_utc_2049_generalized_2050_and_validity_bounds() {
    let der = cert_with_times(tlv(0x17, b"491231235959Z"), tlv(0x18, b"20500101000000Z"));
    let cert = PeerCert::from_der(&der).expect("2049 UTCTime to 2050 GeneralizedTime");
    assert_eq!(cert.not_before(), 2_524_607_999);
    assert_eq!(cert.not_after(), 2_524_608_000);
    assert!(matches!(
        cert.check_validity(cert.not_before() - 1),
        Err(TlsError::CertificateNotYetValid { .. })
    ));
    assert!(cert.check_validity(cert.not_before()).is_ok());
    assert!(cert.check_validity(cert.not_after()).is_ok());
    assert!(matches!(
        cert.check_validity(cert.not_after() + 1),
        Err(TlsError::CertificateExpired { .. })
    ));
}

#[test]
fn enforces_1950_utc_epoch_and_leap_year_bounds() {
    let leap_ok = cert_with_times(tlv(0x18, b"20240229000000Z"), tlv(0x18, b"20240301000000Z"));
    let pre_1970 = cert_with_times(tlv(0x17, b"500101000000Z"), tlv(0x17, b"991231235959Z"));
    let bad_leap = cert_with_times(tlv(0x18, b"21000229000000Z"), tlv(0x18, b"21000301000000Z"));
    let reversed = cert_with_times(tlv(0x17, b"260101000000Z"), tlv(0x17, b"250101000000Z"));
    assert!(PeerCert::from_der(&leap_ok).is_ok());
    for bad in [pre_1970, bad_leap, reversed] {
        assert_malformed(&bad);
    }
}

#[test]
fn rejects_indefinite_non_minimal_trailing_oversize_and_bad_bit_string() {
    let mut with_trailing = std_v3(1, 0);
    with_trailing.push(0x00);
    let alg = seq(&[tlv(0x06, EC_PUBKEY_OID)]);
    let bad_bits = cert_with_spki(Some(2), seq(&[alg.clone(), tlv(0x03, &[0x08, 0xFF])]), None);
    let bad_pad = cert_with_spki(Some(2), seq(&[alg, tlv(0x03, &[0x01, 0xFF])]), None);
    let too_large = vec![0x30; MAX_CERT_DER_BYTES + 1];
    let samples: [&[u8]; 7] = [
        &with_trailing,
        &[0x30, 0x80, 0x00, 0x00],
        &[0x30, 0x81, 0x02, 0x05, 0x00],
        &[0x30, 0x82, 0x00, 0x80],
        &too_large,
        &bad_bits,
        &bad_pad,
    ];
    for sample in samples {
        assert_malformed(sample);
    }
}

#[test]
fn memory_pin_store_enforces_first_use_and_reports_mismatch_digests() {
    let cert_a = PeerCert::from_der(&std_v3(1, 0)).unwrap();
    let cert_a_renewed = PeerCert::from_der(&std_v3(2, 0)).unwrap();
    let cert_b = PeerCert::from_der(&std_v3(3, 9)).unwrap();
    let upper = PinTarget::new(ServerName::parse("Example.COM").unwrap(), 50002);
    let lower = PinTarget::new(ServerName::parse("example.com").unwrap(), 50002);
    let leaf_pin = CertPin::from_cert(&cert_a, PinKind::LeafSha256);
    let spki_pin = CertPin::from_cert(&cert_a, PinKind::SpkiSha256);

    let mut store = MemoryPinStore::new();
    assert!(store.record_first_use(&upper, leaf_pin).is_ok());
    assert_eq!(store.get_pin(&lower).unwrap(), Some(leaf_pin));
    assert!(store.record_first_use(&lower, spki_pin).is_err());
    assert!(matches!(
        leaf_pin.verify_cert(&cert_a_renewed),
        Err(TlsError::PinMismatch { expected, actual_leaf_sha256, actual_spki_sha256 })
            if expected == leaf_pin
                && actual_leaf_sha256 == cert_a_renewed.leaf_sha256()
                && actual_spki_sha256 == cert_a_renewed.spki_sha256()
    ));
    assert!(spki_pin.verify_cert(&cert_a_renewed).is_ok());
    assert!(spki_pin.verify_cert(&cert_b).is_err());
    assert_eq!(store.replace_pin(lower.clone(), spki_pin), Some(leaf_pin));
    assert_eq!(store.remove_pin(&lower), Some(spki_pin));
    assert!(store.is_empty());
}

#[test]
fn pin_hex_round_trips_and_rejects_bad_hex() {
    let pin = CertPin::from_hex(PinKind::SpkiSha256, KNOWN_SPKI_HEX).unwrap();
    assert_eq!(pin.to_hex(), KNOWN_SPKI_HEX);
    assert_eq!(
        CertPin::from_hex(PinKind::SpkiSha256, &KNOWN_SPKI_HEX.to_uppercase()),
        Ok(pin)
    );
    assert_eq!(
        CertPin::from_hex(PinKind::LeafSha256, "dead"),
        Err(InvalidPinHex)
    );
    assert_eq!(
        CertPin::from_hex(PinKind::LeafSha256, &"z".repeat(64)),
        Err(InvalidPinHex)
    );
}

#[test]
fn alpn_validation_enforces_rfc_7301_bounds() {
    let host = ServerName::parse("example.com").unwrap();
    let cfg = TlsConfig::new(host, TrustPolicy::SystemRoots)
        .with_alpn(vec!["h2".into(), "http/1.1".into()])
        .unwrap();
    assert!(cfg.validate().is_ok());
    assert_eq!(Timeouts::default().connect.as_secs(), 10);
    assert!(validate_alpn(&(0..8).map(|i| format!("p{i}")).collect::<Vec<_>>()).is_ok());
    assert!(validate_alpn(&["a".repeat(255)]).is_ok());
    assert!(matches!(
        validate_alpn(&(0..9).map(|i| format!("p{i}")).collect::<Vec<_>>()),
        Err(TlsError::InvalidAlpn)
    ));
    for bad in [
        String::new(),
        "a".repeat(256),
        "a b".into(),
        "h2\0".into(),
        "é".into(),
    ] {
        assert!(matches!(validate_alpn(&[bad]), Err(TlsError::InvalidAlpn)));
    }
}

#[test]
fn tofu_config_rejects_mismatched_target_server() {
    let alpha = ServerName::parse("alpha.example").unwrap();
    let beta = ServerName::parse("beta.example").unwrap();
    let mut store = MemoryPinStore::new();
    let bad = TlsConfig::new(
        alpha.clone(),
        TrustPolicy::Tofu {
            target: PinTarget::new(beta, 50002),
            kind: PinKind::LeafSha256,
            store: &mut store,
        },
    );
    assert!(matches!(bad.validate(), Err(TlsError::InvalidServerName)));
    let good = TlsConfig::new(
        alpha.clone(),
        TrustPolicy::Tofu {
            target: PinTarget::new(alpha, 50002),
            kind: PinKind::LeafSha256,
            store: &mut store,
        },
    );
    assert!(good.validate().is_ok());
}
