//! This module parses a peer's leaf DER X.509 certificate and extracts its SPKI and digests.

#![forbid(unsafe_code)]

use std::ops::Range;

use sha2::{Digest, Sha256};

use crate::der::{
    parse_time, DerReader, Tlv, MAX_CERT_DER_BYTES, TAG_BIT_STRING, TAG_BOOLEAN,
    TAG_CTX_0_EXPLICIT, TAG_CTX_1_IMPLICIT, TAG_CTX_2_IMPLICIT, TAG_CTX_3_EXPLICIT, TAG_INTEGER,
    TAG_OCTET_STRING, TAG_OID, TAG_SEQUENCE,
};
use crate::TlsError;

/// `PeerCert` holds a parsed leaf DER X.509 certificate, its SPKI slice and SHA-256 digests.
///
/// Standalone parsing checks the bounded DER envelope, validity timestamps, `SubjectPublicKeyInfo`
/// structure, signature algorithm correspondence, canonical OIDs and extension container syntax.
/// Platform trust evaluation (`SecTrust`) handles signatures, hostname SANs, key algorithms and
/// chain building.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeerCert {
    leaf_der: Vec<u8>,
    spki_range: Range<usize>,
    leaf_sha256: [u8; 32],
    spki_sha256: [u8; 32],
    not_before: u64,
    not_after: u64,
}

impl PeerCert {
    /// `from_der` parses a bounded DER-encoded X.509 leaf certificate and extracts its digests.
    ///
    /// It enforces the 64 KiB cap, shortest-form DER lengths, no trailing bytes, matching outer
    /// and TBS `signatureAlgorithm` bytes, canonical OIDs, valid bit-string padding, ordered
    /// timestamps from 1970 onward and non-empty `Extensions` entries. It treats `issuer`,
    /// `subject`, algorithm parameters and extension payloads as opaque DER TLVs, leaving full
    /// X.509 profile and chain checks to `SecTrust`.
    ///
    /// # Errors
    ///
    /// Any structural or encoding error gives [`TlsError::MalformedCertificate`].
    pub fn from_der(der: &[u8]) -> Result<Self, TlsError> {
        if der.is_empty() || der.len() > MAX_CERT_DER_BYTES {
            return Err(TlsError::MalformedCertificate);
        }
        let mut outer = DerReader::new(der);
        let cert_tlv = outer.expect_tag(TAG_SEQUENCE)?;
        outer.expect_end()?;

        let mut cert = DerReader::with_base(cert_tlv.value, cert_tlv.value_start);
        let tbs_tlv = cert.expect_tag(TAG_SEQUENCE)?;
        let sig_alg = cert.expect_tag(TAG_SEQUENCE)?;
        validate_algorithm_id(sig_alg)?;
        let sig_val = cert.expect_tag(TAG_BIT_STRING)?;
        validate_bit_string(sig_val, false)?;
        cert.expect_end()?;

        let (not_before, not_after, spki_range) = parse_tbs(tbs_tlv, sig_alg.raw)?;
        let leaf_sha256 = sha256(der);
        let spki_sha256 = sha256(&der[spki_range.clone()]);
        Ok(Self {
            leaf_der: der.to_vec(),
            spki_range,
            leaf_sha256,
            spki_sha256,
            not_before,
            not_after,
        })
    }

    /// `leaf_der` returns the complete DER bytes of the peer's leaf certificate.
    pub fn leaf_der(&self) -> &[u8] {
        &self.leaf_der
    }

    /// `spki_der` returns the raw DER TLV of `SubjectPublicKeyInfo`.
    pub fn spki_der(&self) -> &[u8] {
        &self.leaf_der[self.spki_range.clone()]
    }

    /// `leaf_sha256` returns the SHA-256 digest of the leaf certificate DER bytes.
    pub fn leaf_sha256(&self) -> [u8; 32] {
        self.leaf_sha256
    }

    /// `spki_sha256` returns the SHA-256 digest of the `SubjectPublicKeyInfo` DER TLV.
    pub fn spki_sha256(&self) -> [u8; 32] {
        self.spki_sha256
    }

    /// `not_before` returns the start of the certificate validity window, in Unix seconds.
    pub fn not_before(&self) -> u64 {
        self.not_before
    }

    /// `not_after` returns the end of the certificate validity window, in Unix seconds.
    pub fn not_after(&self) -> u64 {
        self.not_after
    }

    /// `check_validity` verifies that `now_unix` falls inside `[not_before, not_after]`.
    ///
    /// # Errors
    ///
    /// A clock before `not_before` gives [`TlsError::CertificateNotYetValid`]. A clock after
    /// `not_after` gives [`TlsError::CertificateExpired`].
    pub fn check_validity(&self, now_unix: u64) -> Result<(), TlsError> {
        if now_unix < self.not_before {
            return Err(TlsError::CertificateNotYetValid {
                not_before: self.not_before,
                now: now_unix,
            });
        }
        if now_unix > self.not_after {
            return Err(TlsError::CertificateExpired {
                not_after: self.not_after,
                now: now_unix,
            });
        }
        Ok(())
    }
}

/// Parses `TBSCertificate` and returns `(not_before, not_after, spki_range)`.
fn parse_tbs(tbs_tlv: Tlv<'_>, outer_sig_alg: &[u8]) -> Result<(u64, u64, Range<usize>), TlsError> {
    let mut tbs = DerReader::with_base(tbs_tlv.value, tbs_tlv.value_start);
    let version = parse_version(&mut tbs)?;
    let serial = tbs.expect_tag(TAG_INTEGER)?;
    validate_integer(serial)?;
    let sig_alg = tbs.expect_tag(TAG_SEQUENCE)?;
    validate_algorithm_id(sig_alg)?;
    if sig_alg.raw != outer_sig_alg {
        return Err(TlsError::MalformedCertificate);
    }
    tbs.expect_tag(TAG_SEQUENCE)?;
    let (not_before, not_after) = parse_validity(tbs.expect_tag(TAG_SEQUENCE)?)?;
    tbs.expect_tag(TAG_SEQUENCE)?;
    let spki_tlv = tbs.expect_tag(TAG_SEQUENCE)?;
    validate_spki(spki_tlv)?;
    validate_tbs_tail(&mut tbs, version)?;
    let range = spki_tlv.raw_start..spki_tlv.raw_start + spki_tlv.raw.len();
    Ok((not_before, not_after, range))
}

/// Parses optional `[0] EXPLICIT version` (`1..=2`), defaulting to v1 (`0`).
fn parse_version(tbs: &mut DerReader<'_>) -> Result<u8, TlsError> {
    if tbs.peek_tag() != Some(TAG_CTX_0_EXPLICIT) {
        return Ok(0);
    }
    let ctx = tbs.expect_tag(TAG_CTX_0_EXPLICIT)?;
    let mut inner = DerReader::new(ctx.value);
    let int_tlv = inner.expect_tag(TAG_INTEGER)?;
    inner.expect_end()?;
    validate_integer(int_tlv)?;
    match int_tlv.value {
        [version @ 1..=2] => Ok(*version),
        _ => Err(TlsError::MalformedCertificate),
    }
}

/// Parses `Validity ::= SEQUENCE { notBefore Time, notAfter Time }` and enforces order.
fn parse_validity(tlv: Tlv<'_>) -> Result<(u64, u64), TlsError> {
    let mut reader = DerReader::new(tlv.value);
    let not_before = parse_time(reader.read_tlv()?)?;
    let not_after = parse_time(reader.read_tlv()?)?;
    reader.expect_end()?;
    if not_before > not_after {
        return Err(TlsError::MalformedCertificate);
    }
    Ok((not_before, not_after))
}

/// Validates `SubjectPublicKeyInfo ::= SEQUENCE { algorithm, subjectPublicKey BIT STRING }`.
fn validate_spki(tlv: Tlv<'_>) -> Result<(), TlsError> {
    let mut reader = DerReader::new(tlv.value);
    let alg = reader.expect_tag(TAG_SEQUENCE)?;
    validate_algorithm_id(alg)?;
    let key_bits = reader.expect_tag(TAG_BIT_STRING)?;
    validate_bit_string(key_bits, true)?;
    reader.expect_end()
}

/// Validates optional `TBSCertificate` trailing fields for v2 and v3 certificates.
fn validate_tbs_tail(tbs: &mut DerReader<'_>, version: u8) -> Result<(), TlsError> {
    if version >= 1 && tbs.peek_tag() == Some(TAG_CTX_1_IMPLICIT) {
        validate_bit_string(tbs.expect_tag(TAG_CTX_1_IMPLICIT)?, false)?;
    }
    if version >= 1 && tbs.peek_tag() == Some(TAG_CTX_2_IMPLICIT) {
        validate_bit_string(tbs.expect_tag(TAG_CTX_2_IMPLICIT)?, false)?;
    }
    if version >= 2 && tbs.peek_tag() == Some(TAG_CTX_3_EXPLICIT) {
        let ext = tbs.expect_tag(TAG_CTX_3_EXPLICIT)?;
        let mut inner = DerReader::new(ext.value);
        let exts = inner.expect_tag(TAG_SEQUENCE)?;
        inner.expect_end()?;
        validate_extensions(exts)?;
    }
    tbs.expect_end()
}

/// Validates `Extensions ::= SEQUENCE SIZE (1..MAX) OF Extension` per RFC 5280 section 4.1.
fn validate_extensions(tlv: Tlv<'_>) -> Result<(), TlsError> {
    let mut reader = DerReader::new(tlv.value);
    if reader.is_empty() {
        return Err(TlsError::MalformedCertificate);
    }
    while !reader.is_empty() {
        let item = reader.expect_tag(TAG_SEQUENCE)?;
        let mut ext = DerReader::new(item.value);
        validate_oid(ext.expect_tag(TAG_OID)?.value)?;
        if ext.peek_tag() == Some(TAG_BOOLEAN) && ext.expect_tag(TAG_BOOLEAN)?.value != [0xFF] {
            return Err(TlsError::MalformedCertificate);
        }
        ext.expect_tag(TAG_OCTET_STRING)?;
        ext.expect_end()?;
    }
    Ok(())
}

/// Validates that an `AlgorithmIdentifier` starts with a canonical DER OID.
fn validate_algorithm_id(tlv: Tlv<'_>) -> Result<(), TlsError> {
    let mut reader = DerReader::new(tlv.value);
    validate_oid(reader.expect_tag(TAG_OID)?.value)?;
    if !reader.is_empty() {
        let _ = reader.read_tlv()?;
    }
    reader.expect_end()
}

/// Validates canonical X.690 base-128 subidentifiers in an `OBJECT IDENTIFIER`.
fn validate_oid(bytes: &[u8]) -> Result<(), TlsError> {
    if bytes.is_empty() || (bytes[bytes.len() - 1] & 0x80) != 0 {
        return Err(TlsError::MalformedCertificate);
    }
    let mut at_start = true;
    for &byte in bytes {
        if at_start && byte == 0x80 {
            return Err(TlsError::MalformedCertificate);
        }
        at_start = (byte & 0x80) == 0;
    }
    Ok(())
}

/// Validates minimal DER encoding of an `INTEGER` value.
fn validate_integer(tlv: Tlv<'_>) -> Result<(), TlsError> {
    if tlv.value.is_empty() {
        return Err(TlsError::MalformedCertificate);
    }
    if tlv.value.len() > 1 {
        let first = tlv.value[0];
        let second = tlv.value[1];
        if (first == 0x00 && (second & 0x80) == 0) || (first == 0xFF && (second & 0x80) != 0) {
            return Err(TlsError::MalformedCertificate);
        }
    }
    Ok(())
}

/// Validates a DER `BIT STRING` unused-bit count and zeroed trailing padding bits.
fn validate_bit_string(tlv: Tlv<'_>, require_non_empty: bool) -> Result<(), TlsError> {
    let (&unused, body) = tlv
        .value
        .split_first()
        .ok_or(TlsError::MalformedCertificate)?;
    if unused > 7 || (require_non_empty && body.is_empty()) {
        return Err(TlsError::MalformedCertificate);
    }
    if body.is_empty() {
        return if unused == 0 {
            Ok(())
        } else {
            Err(TlsError::MalformedCertificate)
        };
    }
    let last = body[body.len() - 1];
    let mask = (1u8 << unused) - 1;
    if (last & mask) != 0 {
        return Err(TlsError::MalformedCertificate);
    }
    Ok(())
}

/// Computes a 32-byte SHA-256 digest using RustCrypto's `sha2`.
fn sha256(bytes: &[u8]) -> [u8; 32] {
    let digest = Sha256::digest(bytes);
    let mut out = [0u8; 32];
    out.copy_from_slice(&digest);
    out
}
