//! Fixed-byte vectors for the `OFWPEND1` pending Enclave key record.

use super::{parse_cases, Case};
use crate::{PendingKind, PendingOrigin, PendingRecord, Platform, StoreId};

const CASES: &str = include_str!("../../tests/vectors/pending.txt");

fn check_case(c: &Case, expected_platform: Platform) {
    let raw = c.hex("record");
    let rec = PendingRecord::parse(&raw).expect("valid pending vector");
    assert_eq!(rec.platform(), expected_platform);
    assert_eq!(rec.store_id(), StoreId::new(c.arr("store")));
    let want_origin = match c.u8("origin") {
        1 => PendingOrigin::Create,
        2 => PendingOrigin::Change,
        other => panic!("unexpected origin {other}"),
    };
    assert_eq!(rec.origin(), want_origin);
    assert_eq!(rec.entries().len(), 2);
    for (idx, entry) in rec.entries().iter().enumerate() {
        let want_kind = match c.u8(&format!("kind{idx}")) {
            1 => PendingKind::Created,
            2 => PendingKind::Retiring,
            other => panic!("unexpected kind {other}"),
        };
        assert_eq!(entry.kind(), want_kind);
        assert_eq!(entry.tag(), c.raw(&format!("tag{idx}")));
        assert_eq!(entry.pk(), &c.arr(&format!("pk{idx}")));
    }
    assert_eq!(rec.to_bytes(), raw);
}

#[test]
fn desktop_pending_record_vector() {
    let cases = parse_cases(CASES);
    check_case(&cases[0], Platform::Desktop);
}

#[cfg(feature = "mac-signer")]
#[test]
fn mac_signer_pending_record_vector() {
    let cases = parse_cases(CASES);
    check_case(&cases[1], Platform::MacSigner);
}

#[cfg(not(feature = "mac-signer"))]
#[test]
fn mac_signer_pending_record_vector_refused_without_feature() {
    let cases = parse_cases(CASES);
    let raw = cases[1].hex("record");
    assert_eq!(
        PendingRecord::parse(&raw).unwrap_err(),
        crate::PendingError::InvalidPlatform
    );
}
