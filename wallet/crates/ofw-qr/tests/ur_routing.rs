//! Route validated fountain parts without committing a decoder to another scan.

mod common_ur;

use common_ur::{cbor_bytes, crc32, forge_multipart_cbor, forge_multipart_ur};
use ofw_qr::ur::{
    Received, UrDecoder, UrEncoder, UrError, UrFragment, UrPart, UrType, MAX_PART_LEN,
    SWITCH_AFTER_PARTS,
};

fn fragment(text: &str) -> UrFragment {
    let UrPart::Fragment(part) = UrPart::parse(text.as_bytes()).unwrap() else {
        panic!("expected an animated part");
    };
    part
}

fn forged(seq: u32, count: u32, len: u32, checksum: u32, data: &[u8]) -> String {
    let body = forge_multipart_cbor(seq, count, len, checksum, data);
    forge_multipart_ur(UrType::Psbt, &format!("{seq}-{count}"), &body)
}

#[test]
fn routing_matches_the_decoder_identity_including_fragment_width() {
    let first = forged(1, 2, 100, 123, &[1; 50]);
    let key = fragment(&first).key();
    assert_eq!(key, fragment(&first.to_ascii_lowercase()).key());
    assert_eq!(key, fragment(&forged(2, 2, 100, 123, &[2; 50])).key());
    assert_ne!(key, fragment(&forged(1, 2, 100, 123, &[1; 60])).key());
    for other in [
        first.replace("PSBT", "CRYPTO-PSBT"),
        forged(1, 3, 100, 123, &[1; 34]),
        forged(1, 2, 99, 123, &[1; 50]),
        forged(1, 2, 100, 124, &[1; 50]),
    ] {
        assert_ne!(key, fragment(&other).key());
    }
}

#[test]
fn routing_refuses_bad_parts_before_allocating_a_decoder() {
    let malformed = forged(1, 3, 100, 123, &[1; 50]);
    let mut damaged = forged(1, 2, 100, 123, &[1; 50]);
    damaged.pop();
    for bad in [malformed, damaged, "u".repeat(MAX_PART_LEN + 1)] {
        let err = UrDecoder::new().receive(bad.as_bytes()).unwrap_err();
        assert!(matches!(UrPart::parse(bad.as_bytes()), Err(e) if e == err));
    }
}

#[test]
fn both_standalone_encodings_finish_during_parsing() {
    let payload = b"single";
    let message = cbor_bytes(payload);
    let single = UrEncoder::new(UrType::Psbt, payload, 32)
        .unwrap()
        .next_part();
    let one = forged(1, 1, message.len() as u32, crc32(&message), &message);
    for part in [single, one] {
        let UrPart::Complete(done) = UrPart::parse(part.as_bytes()).unwrap() else {
            panic!("expected a complete message");
        };
        assert_eq!(done.payload, payload);
    }
    let bad = forged(1, 1, message.len() as u32, 0, &message);
    assert!(matches!(
        UrPart::parse(bad.as_bytes()),
        Err(UrError::BadChecksum)
    ));
}

#[test]
fn routed_fragments_cannot_switch_to_a_different_width_or_message() {
    let mut decoder = UrDecoder::new();
    let payload = [42; 98];
    let data = cbor_bytes(&payload);
    let sum = crc32(&data);
    let first = forged(1, 2, 100, sum, &data[..50]);
    let last = forged(2, 2, 100, sum, &data[50..]);
    decoder.receive_fragment(fragment(&first)).unwrap();
    for seq in 1..=SWITCH_AFTER_PARTS as u32 {
        let wide = forged(seq, 2, 100, sum, &[0; 60]);
        assert_eq!(
            decoder.receive_fragment(fragment(&wide)),
            Err(UrError::OtherMessage)
        );
    }
    let other = forged(2, 2, 100, sum ^ 1, &[0; 50]);
    assert_eq!(
        decoder.receive_fragment(fragment(&other)),
        Err(UrError::OtherMessage)
    );
    let Received::Complete(done) = decoder.receive_fragment(fragment(&last)).unwrap() else {
        panic!("lost the first part");
    };
    assert_eq!(done.payload, payload);
    assert!(!decoder.has_active());
}

#[test]
fn a_repeated_mixed_equation_does_not_increase_the_store() {
    let mut encoder = UrEncoder::new(UrType::Psbt, &[1; 240], 32).unwrap();
    for _ in 0..encoder.fragment_count() {
        encoder.next_part();
    }
    for _ in 0..32 {
        let mut decoder = UrDecoder::new();
        let part = encoder.next_part();
        decoder.receive_fragment(fragment(&part)).unwrap();
        if decoder.mixed_store_len() == 1 {
            decoder.receive_fragment(fragment(&part)).unwrap();
            assert_eq!(decoder.mixed_store_len(), 1);
            return;
        }
    }
    panic!("no mixed equation");
}
