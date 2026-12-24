//! Format parser, serializer and refusal tests for `OFWPEND1` records.

use sha2::{Digest, Sha256};

use super::{
    pending_enclave_tags, PendingEntry, PendingError, PendingOrigin, PendingRecord,
    MAX_PENDING_ENTRIES, MAX_PENDING_LEN, PENDING_DIGEST_LEN, PENDING_MAGIC,
};
use crate::fakes::FakeWorld;
use crate::format::Platform;
use crate::keys::{StoreId, POINT_LEN};
use crate::CleanupError;

const STORE: StoreId = StoreId::new([0x11; 16]);
const OTHER_STORE: StoreId = StoreId::new([0x22; 16]);

fn valid_pk() -> [u8; POINT_LEN] {
    let hex = "046ff03b949241ce1dadd43519e6960e0a85b41a69a05c328103aa2bce1594ca163c4f753a55bf01dc53f6c0b0c7eee78b40c6ff7d25a96e2282b989cef71c144a";
    ofw_codec::hex::decode(hex).unwrap().try_into().unwrap()
}

fn wallet_tag(store: StoreId, slot_byte: u8, salt_byte: u8) -> String {
    format!(
        "org.openfrost.wallet.ks.{}.{:02x}{}.{:02x}{}",
        store.to_hex(),
        slot_byte,
        "aa".repeat(15),
        salt_byte,
        "bb".repeat(7),
    )
}

fn raw_record(
    platform: u8,
    store: StoreId,
    origin: u8,
    entries: &[(u8, &[u8], [u8; 65])],
) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&PENDING_MAGIC);
    out.push(platform);
    out.extend_from_slice(store.as_bytes());
    out.push(origin);
    out.push(entries.len() as u8);
    for (kind, tag, pk) in entries {
        out.push(*kind);
        out.push(tag.len() as u8);
        out.extend_from_slice(tag);
        out.extend_from_slice(pk);
    }
    let digest: [u8; PENDING_DIGEST_LEN] = Sha256::digest(&out).into();
    out.extend_from_slice(&digest);
    out
}

#[test]
fn round_trip_desktop_and_max_entries() {
    let mut entries = Vec::new();
    for i in 0..MAX_PENDING_ENTRIES as u8 {
        let tag = wallet_tag(STORE, i, i);
        entries.push(if i % 2 == 0 {
            PendingEntry::created(tag)
        } else {
            PendingEntry::retiring(tag, valid_pk())
        });
    }
    let rec = PendingRecord::new(Platform::Desktop, STORE, PendingOrigin::Create, entries)
        .expect("64 valid entries");
    let bytes = rec.to_bytes();
    assert!(bytes.len() <= MAX_PENDING_LEN);
    assert_eq!(PendingRecord::parse(&bytes), Ok(rec));
}

#[test]
fn refuses_oversize_truncated_bad_magic_and_bad_digest() {
    let oversize = vec![0u8; MAX_PENDING_LEN + 1];
    assert_eq!(PendingRecord::parse(&oversize), Err(PendingError::TooLarge));
    assert_eq!(
        PendingRecord::parse(&[0u8; 10]),
        Err(PendingError::Truncated)
    );

    let tag = wallet_tag(STORE, 1, 1);
    let good = raw_record(2, STORE, 1, &[(1, tag.as_bytes(), [0; 65])]);
    let mut bad_magic = good.clone();
    bad_magic[0] ^= 1;
    assert_eq!(
        PendingRecord::parse(&bad_magic),
        Err(PendingError::BadMagic)
    );

    let mut bad_digest = good;
    *bad_digest.last_mut().unwrap() ^= 1;
    assert_eq!(
        PendingRecord::parse(&bad_digest),
        Err(PendingError::BadDigest)
    );
}

#[test]
fn refuses_bad_header_fields() {
    let tag = wallet_tag(STORE, 1, 1);
    let e = [(1, tag.as_bytes(), [0; 65])];
    for plat in [0u8, 1, 4, 255] {
        let raw = raw_record(plat, STORE, 1, &e);
        assert_eq!(
            PendingRecord::parse(&raw),
            Err(PendingError::InvalidPlatform)
        );
    }
    for origin in [0u8, 3, 255] {
        let raw = raw_record(2, STORE, origin, &e);
        assert_eq!(PendingRecord::parse(&raw), Err(PendingError::InvalidOrigin));
    }
    let empty = raw_record(2, STORE, 1, &[]);
    assert_eq!(
        PendingRecord::parse(&empty),
        Err(PendingError::BadEntryCount)
    );
}

#[test]
fn refuses_over_count_and_trailing_bytes() {
    let over_count: Vec<_> = (0..=MAX_PENDING_ENTRIES as u8)
        .map(|i| (1, wallet_tag(STORE, i, i).into_bytes(), [0; 65]))
        .collect();
    let refs: Vec<_> = over_count
        .iter()
        .map(|(k, t, p)| (*k, t.as_slice(), *p))
        .collect();
    assert_eq!(
        PendingRecord::parse(&raw_record(2, STORE, 1, &refs)),
        Err(PendingError::BadEntryCount)
    );
    let tag = wallet_tag(STORE, 1, 1);
    let mut with_tail = raw_record(2, STORE, 1, &[(1, tag.as_bytes(), [0; 65])]);
    with_tail.truncate(with_tail.len() - PENDING_DIGEST_LEN);
    with_tail.push(0x99);
    let d: [u8; 32] = Sha256::digest(&with_tail).into();
    with_tail.extend_from_slice(&d);
    assert_eq!(
        PendingRecord::parse(&with_tail),
        Err(PendingError::TrailingBytes)
    );
}

#[test]
fn refuses_unknown_kind_order_and_duplicate() {
    let t1 = wallet_tag(STORE, 1, 1);
    let t2 = wallet_tag(STORE, 2, 2);
    for kind in [0u8, 3, 255] {
        let raw = raw_record(2, STORE, 2, &[(kind, t1.as_bytes(), [0; 65])]);
        assert_eq!(PendingRecord::parse(&raw), Err(PendingError::UnknownKind));
    }
    let unsorted = raw_record(
        2,
        STORE,
        2,
        &[(1, t2.as_bytes(), [0; 65]), (1, t1.as_bytes(), [0; 65])],
    );
    assert_eq!(
        PendingRecord::parse(&unsorted),
        Err(PendingError::UnsortedTags)
    );
    let dup = raw_record(
        2,
        STORE,
        2,
        &[(1, t1.as_bytes(), [0; 65]), (2, t1.as_bytes(), valid_pk())],
    );
    assert_eq!(PendingRecord::parse(&dup), Err(PendingError::DuplicateTag));
}

#[test]
fn refuses_invalid_created_and_retiring_keys() {
    let t1 = wallet_tag(STORE, 1, 1);
    let mut nonzero = [0u8; 65];
    nonzero[64] = 1;
    assert_eq!(
        PendingRecord::parse(&raw_record(2, STORE, 2, &[(1, t1.as_bytes(), nonzero)])),
        Err(PendingError::NonZeroCreatedKey)
    );
    let mut off_curve = valid_pk();
    off_curve[64] ^= 1;
    assert_eq!(
        PendingRecord::parse(&raw_record(2, STORE, 2, &[(2, t1.as_bytes(), off_curve)])),
        Err(PendingError::InvalidRetiringKey)
    );
    let mut wrong_prefix = valid_pk();
    wrong_prefix[0] = 0x02;
    assert_eq!(
        PendingRecord::parse(&raw_record(
            2,
            STORE,
            2,
            &[(2, t1.as_bytes(), wrong_prefix)]
        )),
        Err(PendingError::InvalidRetiringKey)
    );
}

#[test]
fn refuses_wrong_store_wrong_form_uppercase_and_bad_tag_lengths() {
    let wrong_store = wallet_tag(OTHER_STORE, 1, 1);
    let signer_tag = format!(
        "org.openfrost.signer.ks.{}.{}.{}",
        STORE.to_hex(),
        "11".repeat(16),
        "22".repeat(8)
    );
    let bind_tag = format!("org.openfrost.signer.bind.{}", "99".repeat(16));
    let upper_tag = wallet_tag(STORE, 0xAB, 0xCD).replace("ab", "AB");
    for bad in [&wrong_store, &signer_tag, &bind_tag, &upper_tag] {
        let raw = raw_record(2, STORE, 2, &[(1, bad.as_bytes(), [0; 65])]);
        assert_eq!(PendingRecord::parse(&raw), Err(PendingError::InvalidTag));
    }
    let zero_len = raw_record(2, STORE, 2, &[(1, b"", [0; 65])]);
    assert_eq!(
        PendingRecord::parse(&zero_len),
        Err(PendingError::BadTagLength)
    );
    let long_tag = vec![b'a'; 129];
    let over_len = raw_record(2, STORE, 2, &[(1, &long_tag, [0; 65])]);
    assert_eq!(
        PendingRecord::parse(&over_len),
        Err(PendingError::BadTagLength)
    );
}

#[cfg(feature = "mac-signer")]
#[test]
fn mac_signer_accepts_signer_factor_and_binding_tags_and_rejects_wallet_tags() {
    let bind = format!("org.openfrost.signer.bind.{}", "99".repeat(16));
    let ks = format!(
        "org.openfrost.signer.ks.{}.{}.{}",
        STORE.to_hex(),
        "22".repeat(16),
        "44".repeat(8)
    );
    let rec = PendingRecord::new(
        Platform::MacSigner,
        STORE,
        PendingOrigin::Change,
        vec![
            PendingEntry::retiring(bind, valid_pk()),
            PendingEntry::created(ks),
        ],
    )
    .expect("valid platform 3 record");
    assert_eq!(PendingRecord::parse(&rec.to_bytes()), Ok(rec));
    let wallet = wallet_tag(STORE, 1, 1);
    let bad = raw_record(3, STORE, 2, &[(1, wallet.as_bytes(), [0; 65])]);
    assert_eq!(PendingRecord::parse(&bad), Err(PendingError::InvalidTag));
}

#[test]
fn pending_enclave_tags_reads_empty_valid_and_invalid_records() {
    let world = FakeWorld::new();
    assert_eq!(world.with_env(false, pending_enclave_tags), Ok(Vec::new()));
    let tag = wallet_tag(STORE, 1, 2);
    let rec = PendingRecord::new(
        Platform::Desktop,
        STORE,
        PendingOrigin::Change,
        vec![PendingEntry::created(tag.clone())],
    )
    .unwrap();
    world.0.borrow_mut().volatile_pending = Some(rec.to_bytes());
    assert_eq!(world.with_env(false, pending_enclave_tags), Ok(vec![tag]));
    world.0.borrow_mut().volatile_pending = Some(b"corrupt".to_vec());
    assert_eq!(
        world.with_env(false, pending_enclave_tags),
        Err(CleanupError::PendingRecord)
    );
}
