//! Unit tests for `OFWL` v1 binary coding, caps, `OFWS` v1 AEAD sealing and `DropHook` wipes.

#![forbid(unsafe_code)]

use ofw_keyslot::RekeyClock;
use ofw_secret::{watch, Secret};
use ofw_tls::{CertPin, PinTarget, ServerName};

use crate::codec::{
    decode_plaintext, encode_plaintext_into, fuzz_decode_plaintext, measure_plaintext,
};
use crate::record::{AppendedEvent, RecordKey, WalletData, MAX_RECORDS, MAX_SECRET_VALUE_BYTES};
use crate::seal::{seal_raw_plaintext_for_test, seal_state, unseal_state};
use crate::{FormatError, StorageError};

fn sample_data() -> WalletData {
    let mut data = WalletData::new(RekeyClock::at_rekey(1_750_000_000, 20_254));
    data.snapshot = Some((1, Secret::from_bytes(b"snapshot-payload")));
    let t1 = PinTarget::new(ServerName::parse("electrum.example").unwrap(), 50002);
    let t2 = PinTarget::new(ServerName::parse("[::1]").unwrap(), 50001);
    data.pins
        .insert(t1.clone(), CertPin::LeafSha256([0x11; 32]));
    data.pin_seqs.insert(t1, 2);
    data.pins
        .insert(t2.clone(), CertPin::SpkiSha256([0x22; 32]));
    data.pin_seqs.insert(t2, 3);
    let sk = RecordKey::parse("core.rpc.cookie").unwrap();
    data.secrets
        .insert(sk, (4, Secret::from_bytes(b"rpc-secret-canary")));
    let ck = RecordKey::parse("backend.endpoint").unwrap();
    data.configs.insert(ck, (5, b"127.0.0.1:8332".to_vec()));
    data.events.push(AppendedEvent {
        seq: 6,
        topic: RecordKey::parse("sync.tip").unwrap(),
        payload: b"height=850000".to_vec(),
    });
    data.next_seq = 7;
    data
}

fn assert_one_wiped() {
    let wiped = watch::take();
    assert_eq!(wiped.len(), 1);
    assert!(wiped[0].after().bytes.iter().all(|&b| b == 0));
}

#[test]
fn round_trip_all_record_kinds_and_deterministic_reencode() {
    let data = sample_data();
    let len = measure_plaintext(&data, None).expect("measure");
    let mut pt = Secret::try_with_capacity(len).unwrap();
    encode_plaintext_into(&data, None, &mut pt).expect("encode");
    assert_eq!(pt.len(), len);
    fuzz_decode_plaintext(pt.as_bytes()).expect("deterministic round trip");

    let key = [0x33u8; 32];
    let sealed = seal_state(&data, None, 7, &key, [0x44u8; 12]).expect("seal");
    let decoded = unseal_state(&sealed, 7, &key).expect("unseal");
    assert_eq!(decoded.rekey_clock, data.rekey_clock);
    assert_eq!(
        decoded.snapshot.as_ref().map(|(s, b)| (*s, b.as_bytes())),
        data.snapshot.as_ref().map(|(s, b)| (*s, b.as_bytes())),
    );
    assert_eq!(decoded.pins, data.pins);
    assert_eq!(decoded.configs, data.configs);
    assert_eq!(decoded.events, data.events);
    let sec = decoded
        .secrets
        .get(&RecordKey::parse("core.rpc.cookie").unwrap())
        .unwrap();
    assert_eq!(sec.1.as_bytes(), b"rpc-secret-canary");
    assert!(!format!("{decoded:?}").contains("rpc-secret-canary"));
}

#[test]
fn every_bit_flip_and_aad_or_key_mismatch_fails_closed() {
    let data = sample_data();
    let key = [0x55u8; 32];
    let sealed = seal_state(&data, None, 11, &key, [0x77u8; 12]).expect("seal");
    assert_eq!(
        unseal_state(&sealed, 12, &key).unwrap_err(),
        StorageError::AuthFailed
    );
    assert_eq!(
        unseal_state(&sealed, 11, &[0x66u8; 32]).unwrap_err(),
        StorageError::AuthFailed
    );
    assert_eq!(
        seal_state(&data, None, 11, &key, [0u8; 12]).unwrap_err(),
        StorageError::Entropy
    );
    for idx in 0..sealed.len() {
        for bit in 0..8 {
            let mut flipped = sealed.clone();
            flipped[idx] ^= 1u8 << bit;
            assert!(
                unseal_state(&flipped, 11, &key).is_err(),
                "byte {idx} bit {bit} accepted"
            );
        }
    }
}

#[test]
fn drop_hooks_verify_wipes_on_seal_unseal_auth_fail_and_parse_fail() {
    let data = sample_data();
    let (key, nonce) = ([0x88u8; 32], [0x99u8; 12]);
    watch::take();
    let sealed = seal_state(&data, None, 1, &key, nonce).expect("seal");
    assert_one_wiped();
    let _ok = unseal_state(&sealed, 1, &key).expect("unseal ok");
    assert_one_wiped();
    let mut bad_tag = sealed.clone();
    *bad_tag.last_mut().unwrap() ^= 0xFF;
    assert_eq!(
        unseal_state(&bad_tag, 1, &key).unwrap_err(),
        StorageError::AuthFailed
    );
    assert_one_wiped();
    let bad_inner = seal_raw_plaintext_for_test(b"NOT_OFWL_SECRET_BYTES", 1, &key, nonce);
    assert!(matches!(
        unseal_state(&bad_inner, 1, &key),
        Err(StorageError::Format(_))
    ));
    assert_one_wiped();
}

fn minimal_ofwl_header() -> Vec<u8> {
    let mut hdr = vec![0u8; 38];
    hdr[..5].copy_from_slice(b"OFWL\x01");
    hdr[26] = 1;
    hdr
}

fn assert_header_err(mutate: impl FnOnce(&mut Vec<u8>), expected: FormatError) {
    let mut hdr = minimal_ofwl_header();
    mutate(&mut hdr);
    assert_eq!(decode_plaintext(&hdr).unwrap_err(), expected);
}

#[test]
fn decode_rejects_bad_headers_clock_trailing_and_oversized_count() {
    assert_eq!(
        decode_plaintext(b"short").unwrap_err(),
        FormatError::TooShort
    );
    assert_header_err(|h| h[..4].copy_from_slice(b"BAD!"), FormatError::BadMagic);
    assert_header_err(|h| h[4] = 2, FormatError::UnsupportedVersion);
    assert_header_err(|h| h[21] = 2, FormatError::BadClock);
    assert_header_err(|h| h[22] = 1, FormatError::BadClock);
    assert_header_err(
        |h| {
            h[5..13].copy_from_slice(&100i64.to_le_bytes());
            h[13..21].copy_from_slice(&50i64.to_le_bytes());
        },
        FormatError::BadClock,
    );
    assert_header_err(|h| h.push(0xAA), FormatError::TrailingBytes);
    assert_header_err(
        |h| h[34..38].copy_from_slice(&500u32.to_le_bytes()),
        FormatError::Truncated,
    );
    assert_header_err(
        |h| h[34..38].copy_from_slice(&((MAX_RECORDS + 1) as u32).to_le_bytes()),
        FormatError::LimitExceeded,
    );
}

#[test]
fn decode_rejects_duplicate_snapshots() {
    let mut data = WalletData::new(RekeyClock::at_rekey(10, 0));
    data.snapshot = Some((1, Secret::from_bytes(b"a")));
    data.next_seq = 2;
    let len = measure_plaintext(&data, None).unwrap();
    let mut pt = Secret::try_with_capacity(len).unwrap();
    encode_plaintext_into(&data, None, &mut pt).unwrap();
    let mut dup = pt.as_bytes().to_vec();
    dup[26..34].copy_from_slice(&3u64.to_le_bytes());
    dup[34..38].copy_from_slice(&2u32.to_le_bytes());
    dup.extend_from_slice(&2u64.to_le_bytes());
    dup.extend_from_slice(&[0x01, 1, 0, 0, 0, b'b']);
    assert_eq!(
        decode_plaintext(&dup).unwrap_err(),
        FormatError::DuplicateRecord
    );
}

#[test]
fn measure_and_decode_reject_oversized_secret_values() {
    let mut big = WalletData::new(RekeyClock::at_rekey(10, 0));
    let oversized = Secret::from_bytes(&vec![0x5Au8; MAX_SECRET_VALUE_BYTES + 1]);
    big.secrets
        .insert(RecordKey::parse("big").unwrap(), (1, oversized));
    big.next_seq = 2;
    assert_eq!(
        measure_plaintext(&big, None).unwrap_err(),
        FormatError::LimitExceeded
    );
    let mut raw = minimal_ofwl_header();
    raw[26..34].copy_from_slice(&2u64.to_le_bytes());
    raw[34..38].copy_from_slice(&1u32.to_le_bytes());
    raw.extend_from_slice(&1u64.to_le_bytes());
    raw.push(0x04);
    let val_len = MAX_SECRET_VALUE_BYTES + 1;
    raw.extend_from_slice(&((4 + val_len) as u32).to_le_bytes());
    raw.extend_from_slice(&[3, b'b', b'i', b'g']);
    raw.extend(std::iter::repeat_n(0x5Au8, val_len));
    assert_eq!(
        decode_plaintext(&raw).unwrap_err(),
        FormatError::LimitExceeded
    );
}

#[test]
fn record_key_validation_and_non_canonical_pin_rejection() {
    assert!(RecordKey::parse("a_b-c.09").is_ok());
    for bad in ["", "UPPER", "has space", "bad/slash", &"a".repeat(65)] {
        assert_eq!(RecordKey::parse(bad), Err(FormatError::InvalidKey));
    }
    let mut raw = vec![0u8; 38];
    raw[..5].copy_from_slice(b"OFWL\x01");
    raw[26..34].copy_from_slice(&2u64.to_le_bytes());
    raw[34..38].copy_from_slice(&1u32.to_le_bytes());
    raw.extend_from_slice(&1u64.to_le_bytes());
    raw.push(0x02);
    let host = b"UPPER.example";
    raw.extend_from_slice(&((37 + host.len()) as u32).to_le_bytes());
    raw.extend_from_slice(&50002u16.to_le_bytes());
    raw.extend_from_slice(&(host.len() as u16).to_le_bytes());
    raw.extend_from_slice(host);
    raw.push(1);
    raw.extend_from_slice(&[0xAA; 32]);
    assert_eq!(decode_plaintext(&raw).unwrap_err(), FormatError::InvalidPin);
}
