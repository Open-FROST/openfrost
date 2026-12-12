//! Unit tests for macOS CoreFoundation ALPN checks and offline `SecTrust` hardening.

use std::ptr;

use crate::mac_cf::{
    cf_array_from_owned, cf_array_len, cf_data_from_bytes, cf_string_from_str, cf_string_to_string,
    CfOwned, CfTypeRef, MacBool, CF_FALSE, CF_TRUE,
};
use crate::mac_ssl::verify_alpn_array;
use crate::mac_trust::verify_peer_trust;
use crate::{
    CertPin, MemoryPinStore, PeerCert, PinKind, PinTarget, ServerName, TlsConfig, TlsError,
    TrustPolicy,
};

#[link(name = "Security", kind = "framework")]
extern "C" {
    fn SecCertificateCreateWithData(allocator: CfTypeRef, data: CfTypeRef) -> CfTypeRef;
    fn SecPolicyCreateSSL(server: MacBool, hostname: CfTypeRef) -> CfTypeRef;
    fn SecTrustCreateWithCertificates(
        certs: CfTypeRef,
        policies: CfTypeRef,
        trust: *mut CfTypeRef,
    ) -> i32;
    fn SecTrustGetNetworkFetchAllowed(trust: CfTypeRef, allow_fetch: *mut MacBool) -> i32;
    fn SecTrustCopyPolicies(trust: CfTypeRef, policies: *mut CfTypeRef) -> i32;
}

const ECDSA_SHA256_OID: &[u8] = &[0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x04, 0x03, 0x02];
const EC_PUBKEY_OID: &[u8] = &[0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x02, 0x01];
const P256_OID: &[u8] = &[0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x03, 0x01, 0x07];
const DUMMY_SIG: &[u8] = &[0x00, 0x30, 0x06, 0x02, 0x01, 0x01, 0x02, 0x01, 0x01];
const P256_PUB_G: &[u8] = &[
    0x00, 0x04, 0x6B, 0x17, 0xD1, 0xF2, 0xE1, 0x2C, 0x42, 0x47, 0xF8, 0xBC, 0xE6, 0xE5, 0x63, 0xA4,
    0x40, 0xF2, 0x77, 0x03, 0x7D, 0x81, 0x2D, 0xEB, 0x33, 0xA0, 0xF4, 0xA1, 0x39, 0x45, 0xD8, 0x98,
    0xC2, 0x96, 0x4F, 0xE3, 0x42, 0xE2, 0xFE, 0x1A, 0x7F, 0x9B, 0x8E, 0xE7, 0xEB, 0x4A, 0x7C, 0x0F,
    0x9E, 0x16, 0x2B, 0xCE, 0x33, 0x57, 0x6B, 0x31, 0x5E, 0xCE, 0xCB, 0xB6, 0x40, 0x68, 0x37, 0xBF,
    0x51, 0xF5,
];

fn tlv(tag: u8, val: &[u8]) -> Vec<u8> {
    let mut out = vec![tag];
    if val.len() < 0x80 {
        out.push(val.len() as u8);
    } else {
        let len_bytes = val.len().to_be_bytes();
        let first = len_bytes.iter().position(|&b| b != 0).unwrap();
        let tail = &len_bytes[first..];
        out.push(0x80 | tail.len() as u8);
        out.extend_from_slice(tail);
    }
    out.extend_from_slice(val);
    out
}

fn seq(parts: &[Vec<u8>]) -> Vec<u8> {
    let body: Vec<u8> = parts.iter().flat_map(|p| p.iter().copied()).collect();
    tlv(0x30, &body)
}

fn sample_leaf_der() -> Vec<u8> {
    let alg = seq(&[tlv(0x06, ECDSA_SHA256_OID)]);
    let spki = seq(&[
        seq(&[tlv(0x06, EC_PUBKEY_OID), tlv(0x06, P256_OID)]),
        tlv(0x03, P256_PUB_G),
    ]);
    let rdn = seq(&[tlv(0x06, &[0x55, 0x04, 0x03]), tlv(0x0C, b"tofu.local")]);
    let name = seq(&[tlv(0x31, &rdn)]);
    let validity = seq(&[tlv(0x17, b"250101000000Z"), tlv(0x17, b"350101000000Z")]);
    let tbs = seq(&[
        tlv(0xA0, &tlv(0x02, &[2])),
        tlv(0x02, &[1]),
        alg.clone(),
        name.clone(),
        validity,
        name,
        spki,
    ]);
    seq(&[tbs, alg, tlv(0x03, DUMMY_SIG)])
}

fn make_unevaluated_ssl_trust(leaf_der: &[u8]) -> CfOwned {
    let data = cf_data_from_bytes(leaf_der).expect("CFData");
    // SAFETY: `data` is valid DER; `SecCertificateCreateWithData` returns `+1` or null.
    let cert =
        unsafe { CfOwned::from_owned(SecCertificateCreateWithData(ptr::null(), data.as_ptr())) }
            .expect("SecCertificateCreateWithData");
    let host = cf_string_from_str("tofu.local").expect("CFString");
    // SAFETY: `host` is a valid `CFStringRef`; `SecPolicyCreateSSL` returns `+1` or null.
    let policy = unsafe { CfOwned::from_owned(SecPolicyCreateSSL(CF_TRUE, host.as_ptr())) }
        .expect("SecPolicyCreateSSL");
    let mut raw_trust: CfTypeRef = ptr::null();
    // SAFETY: `cert` and `policy` are valid CF objects; `raw_trust` receives `+1` `SecTrustRef`.
    let status =
        unsafe { SecTrustCreateWithCertificates(cert.as_ptr(), policy.as_ptr(), &mut raw_trust) };
    assert_eq!(status, 0);
    // SAFETY: `raw_trust` is a `+1` retained `SecTrustRef`.
    unsafe { CfOwned::from_owned(raw_trust) }.expect("SecTrustRef")
}

#[test]
fn cf_string_to_string_rejects_embedded_nul_and_preserves_unicode() {
    let plain = cf_string_from_str("http/1.1").unwrap();
    let emoji = cf_string_from_str("a🚀b").unwrap();
    let nul_mid = cf_string_from_str("h2\0evil").unwrap();
    let nul_only = cf_string_from_str("\0").unwrap();
    // SAFETY: All four values are valid `CFStringRef` wrappers.
    unsafe {
        assert_eq!(
            cf_string_to_string(plain.as_ptr()).as_deref(),
            Some("http/1.1")
        );
        assert_eq!(cf_string_to_string(emoji.as_ptr()).as_deref(), Some("a🚀b"));
        assert_eq!(cf_string_to_string(nul_mid.as_ptr()), None);
        assert_eq!(cf_string_to_string(nul_only.as_ptr()), None);
    }
}

fn network_fetch_allowed(trust: &CfOwned) -> MacBool {
    let mut allowed: MacBool = CF_TRUE;
    // SAFETY: `trust` is a valid `SecTrustRef`.
    let status = unsafe { SecTrustGetNetworkFetchAllowed(trust.as_ptr(), &mut allowed) };
    assert_eq!(status, 0);
    allowed
}

fn policy_count(trust: &CfOwned) -> usize {
    let mut raw_policies: CfTypeRef = ptr::null();
    // SAFETY: `trust` is a valid `SecTrustRef`; `raw_policies` receives `+1` `CFArrayRef`.
    let status = unsafe { SecTrustCopyPolicies(trust.as_ptr(), &mut raw_policies) };
    assert_eq!(status, 0);
    // SAFETY: `raw_policies` is a `+1` retained `CFArrayRef`.
    let policies = unsafe { CfOwned::from_owned(raw_policies) }.expect("policies array");
    // SAFETY: `policies` is a valid `CFArrayRef`.
    unsafe { cf_array_len(policies.as_ptr()) }
}

#[test]
fn tofu_trust_disables_network_fetch_and_attaches_offline_revocation_policy() {
    let trust = make_unevaluated_ssl_trust(&sample_leaf_der());
    assert_eq!(network_fetch_allowed(&trust), CF_TRUE);
    let server = ServerName::parse("tofu.local").unwrap();
    let mut store = MemoryPinStore::new();
    let cfg = TlsConfig::new(
        server.clone(),
        TrustPolicy::Tofu {
            target: PinTarget::new(server, 50002),
            kind: PinKind::LeafSha256,
            store: &mut store,
        },
    );
    let _ = verify_peer_trust(&trust, &cfg, 1_750_000_000).expect("TOFU verification succeeds");
    assert_eq!(network_fetch_allowed(&trust), CF_FALSE);
    assert_eq!(policy_count(&trust), 2);
}

#[test]
fn pinned_trust_disables_network_fetch_even_with_different_hostname() {
    let leaf_der = sample_leaf_der();
    let pin = CertPin::from_cert(&PeerCert::from_der(&leaf_der).unwrap(), PinKind::LeafSha256);
    let trust = make_unevaluated_ssl_trust(&leaf_der);
    let cfg = TlsConfig::new(
        ServerName::parse("other.local").unwrap(),
        TrustPolicy::Pinned(pin),
    );
    verify_peer_trust(&trust, &cfg, 1_750_000_000).expect("pinned cert verifies");
    assert_eq!(network_fetch_allowed(&trust), CF_FALSE);
    assert_eq!(policy_count(&trust), 2);
}

fn cf_str_array(items: &[&str]) -> CfOwned {
    let vals: Vec<CfOwned> = items
        .iter()
        .map(|s| cf_string_from_str(s).expect("CFString"))
        .collect();
    cf_array_from_owned(&vals).expect("CFArray")
}

#[test]
fn verify_alpn_array_accepts_single_match_and_rejects_nul_or_multi() {
    let offered = vec!["h2".to_string(), "http/1.1".to_string()];
    assert_eq!(
        verify_alpn_array(&cf_str_array(&[]), &offered).unwrap(),
        None
    );
    assert_eq!(
        verify_alpn_array(&cf_str_array(&["http/1.1"]), &offered)
            .unwrap()
            .as_deref(),
        Some("http/1.1")
    );
    for bad in [&["h3"][..], &["h2\0evil"][..], &["h2", "evil"][..]] {
        assert!(matches!(
            verify_alpn_array(&cf_str_array(bad), &offered),
            Err(TlsError::AlpnMismatch)
        ));
    }
}

struct ZeroCheckReader(bool);

impl std::io::Read for ZeroCheckReader {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.0 = buf.iter().all(|&b| b == 0);
        buf.fill(0x55);
        Ok(buf.len())
    }
}

#[test]
fn ssl_read_cb_zero_initializes_output_buffer_before_read() {
    let bridge = crate::mac_bridge::OwnedBridge::with_deadline(ZeroCheckReader(false), None);
    let mut raw = [0xA5u8; 16];
    let mut len = raw.len();
    // SAFETY: `bridge` is live with no outer reference, `raw` has 16 writable bytes, `len` is valid.
    let status = unsafe {
        crate::mac_io::ssl_read_cb::<ZeroCheckReader>(
            bridge.as_conn_ptr(),
            raw.as_mut_ptr().cast(),
            &mut len,
        )
    };
    assert_eq!(status, 0);
    assert_eq!(len, 16);
    assert!(
        bridge.stream_ref().0,
        "read saw non-zero uninitialized bytes"
    );
    assert_eq!(raw, [0x55u8; 16]);
}

#[test]
fn cf_data_to_vec_enforces_max_len_before_copy() {
    let data = cf_data_from_bytes(&[7u8; 64]).unwrap();
    // SAFETY: `data` is a valid `CFDataRef`.
    unsafe {
        assert_eq!(
            crate::mac_cf::cf_data_to_vec(data.as_ptr(), 64)
                .unwrap()
                .len(),
            64
        );
        assert!(crate::mac_cf::cf_data_to_vec(data.as_ptr(), 63).is_none());
    }
}
