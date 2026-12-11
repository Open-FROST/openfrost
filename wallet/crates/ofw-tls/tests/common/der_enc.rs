//! Pure-Rust DER X.509 encoder helpers for deterministic offline test certificates.

#![forbid(unsafe_code)]

/// Describes a test X.509 v3 certificate to encode and sign in memory.
pub struct CertSpec<'a> {
    pub serial: u8,
    pub subject_cn: &'a str,
    pub issuer_cn: &'a str,
    pub not_before: u64,
    pub not_after: u64,
    pub is_ca: bool,
    pub dns_sans: &'a [&'a str],
    pub ipv4_sans: &'a [[u8; 4]],
}

/// Encodes `TBSCertificate` for an EC P-256 public point (`04 || X || Y`).
pub fn encode_tbs(pub_point: &[u8], spec: &CertSpec<'_>) -> Vec<u8> {
    let spki_alg = seq(&[
        tlv(0x06, &[0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x02, 0x01]),
        tlv(0x06, &[0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x03, 0x01, 0x07]),
    ]);
    let mut key_bits = vec![0x00];
    key_bits.extend_from_slice(pub_point);
    let spki = seq(&[spki_alg, tlv(0x03, &key_bits)]);
    let validity = seq(&[
        encode_x509_time(spec.not_before),
        encode_x509_time(spec.not_after),
    ]);
    seq(&[
        tlv(0xA0, &tlv(0x02, &[0x02])),
        tlv(0x02, &[spec.serial]),
        ecdsa_sha256_alg(),
        encode_cn(spec.issuer_cn),
        validity,
        encode_cn(spec.subject_cn),
        spki,
        tlv(0xA3, &encode_extensions(spec)),
    ])
}

/// Wraps signed `tbs` and DER ECDSA signature bytes into a complete X.509 `Certificate`.
pub fn assemble_cert(tbs: Vec<u8>, der_signature: &[u8]) -> Vec<u8> {
    let mut sig_bits = vec![0x00];
    sig_bits.extend_from_slice(der_signature);
    seq(&[tbs, ecdsa_sha256_alg(), tlv(0x03, &sig_bits)])
}

fn encode_extensions(spec: &CertSpec<'_>) -> Vec<u8> {
    let bc_val = if spec.is_ca {
        seq(&[tlv(0x01, &[0xFF])])
    } else {
        seq(&[])
    };
    let ku_val = tlv(
        0x03,
        if spec.is_ca {
            &[0x01, 0x86]
        } else {
            &[0x07, 0x80]
        },
    );
    let mut exts = vec![
        ext(&[0x55, 0x1D, 0x13], true, &bc_val),
        ext(&[0x55, 0x1D, 0x0F], true, &ku_val),
    ];
    if !spec.is_ca {
        let eku = seq(&[tlv(0x06, &[0x2B, 0x06, 0x01, 0x05, 0x05, 0x07, 0x03, 0x01])]);
        exts.push(ext(&[0x55, 0x1D, 0x25], false, &eku));
    }
    if let Some(san) = encode_san(spec) {
        exts.push(san);
    }
    seq(&exts)
}

fn encode_san(spec: &CertSpec<'_>) -> Option<Vec<u8>> {
    if spec.dns_sans.is_empty() && spec.ipv4_sans.is_empty() {
        return None;
    }
    let mut names = Vec::new();
    for dns in spec.dns_sans {
        names.push(tlv(0x82, dns.as_bytes()));
    }
    for ip in spec.ipv4_sans {
        names.push(tlv(0x87, ip));
    }
    Some(ext(&[0x55, 0x1D, 0x11], false, &seq(&names)))
}

fn ext(oid: &[u8], critical: bool, value: &[u8]) -> Vec<u8> {
    let mut parts = vec![tlv(0x06, oid)];
    if critical {
        parts.push(tlv(0x01, &[0xFF]));
    }
    parts.push(tlv(0x04, value));
    seq(&parts)
}

fn encode_cn(cn: &str) -> Vec<u8> {
    let attr = seq(&[tlv(0x06, &[0x55, 0x04, 0x03]), tlv(0x0C, cn.as_bytes())]);
    seq(&[tlv(0x31, &attr)])
}

fn ecdsa_sha256_alg() -> Vec<u8> {
    seq(&[tlv(0x06, &[0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x04, 0x03, 0x02])])
}

fn encode_x509_time(unix_secs: u64) -> Vec<u8> {
    let days = (unix_secs / 86_400) as i64 + 719_468;
    let sod = unix_secs % 86_400;
    let (h, m, s) = (sod / 3600, (sod % 3600) / 60, sod % 60);
    let era = days.div_euclid(146_097);
    let doe = (days - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(mo <= 2);
    if (1950..=2049).contains(&year) {
        let text = format!("{:02}{mo:02}{d:02}{h:02}{m:02}{s:02}Z", year % 100);
        tlv(0x17, text.as_bytes())
    } else {
        let text = format!("{year:04}{mo:02}{d:02}{h:02}{m:02}{s:02}Z");
        tlv(0x18, text.as_bytes())
    }
}

fn tlv(tag: u8, value: &[u8]) -> Vec<u8> {
    let mut out = vec![tag];
    if value.len() < 0x80 {
        out.push(value.len() as u8);
    } else {
        let be = value.len().to_be_bytes();
        let first = be.iter().position(|&b| b != 0).unwrap_or(be.len() - 1);
        let tail = &be[first..];
        out.push(0x80 | tail.len() as u8);
        out.extend_from_slice(tail);
    }
    out.extend_from_slice(value);
    out
}

fn seq(parts: &[Vec<u8>]) -> Vec<u8> {
    let body: Vec<u8> = parts.iter().flat_map(|p| p.iter().copied()).collect();
    tlv(0x30, &body)
}
