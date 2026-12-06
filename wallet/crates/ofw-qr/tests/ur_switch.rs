//! Integration tests for distinct-part mid-scan switching and valid `1-1` multipart handling.

mod common_ur;

use common_ur::{cbor_bytes, crc32, forge_multipart_cbor, forge_multipart_ur, make_payload};
use ofw_qr::ur::{
    Progress, Received, UrDecoder, UrEncoder, UrError, UrMessage, UrType, SWITCH_AFTER_PARTS,
};

fn partial(known: usize, total: usize) -> Result<Received, UrError> {
    Ok(Received::Partial(Progress {
        fragments_known: known,
        fragments_total: total,
    }))
}

fn complete(ur_type: UrType, payload: Vec<u8>) -> Result<Received, UrError> {
    Ok(Received::Complete(UrMessage { ur_type, payload }))
}

#[test]
fn repeated_single_foreign_part_never_wipes_active_scan() {
    let payload_a = make_payload(30, 81);
    let payload_b = make_payload(30, 82);
    let mut enc_a = UrEncoder::new(UrType::FrostEnvelope, &payload_a, 20).unwrap();
    let mut enc_b = UrEncoder::new(UrType::CryptoPsbt, &payload_b, 20).unwrap();
    assert_eq!(enc_a.fragment_count(), 2);
    assert_eq!(enc_b.fragment_count(), 2);
    let (a1, a2) = (enc_a.next_part(), enc_a.next_part());
    let b1 = enc_b.next_part();

    let mut decoder = UrDecoder::new();
    assert_eq!(decoder.receive(a1.as_bytes()), partial(1, 2));
    for _ in 0..SWITCH_AFTER_PARTS {
        assert_eq!(decoder.receive(b1.as_bytes()), Err(UrError::OtherMessage));
    }
    assert_eq!(
        decoder.receive(a2.as_bytes()),
        complete(UrType::FrostEnvelope, payload_a)
    );
}

#[test]
fn alternating_two_foreign_parts_never_wipe_active_scan() {
    let payload_a = make_payload(30, 83);
    let payload_b = make_payload(30, 84);
    let mut enc_a = UrEncoder::new(UrType::FrostEnvelope, &payload_a, 20).unwrap();
    let mut enc_b = UrEncoder::new(UrType::CryptoPsbt, &payload_b, 20).unwrap();
    let (a1, a2) = (enc_a.next_part(), enc_a.next_part());
    let (b1, b2) = (enc_b.next_part(), enc_b.next_part());

    let mut decoder = UrDecoder::new();
    assert_eq!(decoder.receive(a1.as_bytes()), partial(1, 2));
    for step in 0..(SWITCH_AFTER_PARTS * 2) {
        let foreign = if step % 2 == 0 { &b1 } else { &b2 };
        assert_eq!(
            decoder.receive(foreign.as_bytes()),
            Err(UrError::OtherMessage)
        );
    }
    assert_eq!(
        decoder.receive(a2.as_bytes()),
        complete(UrType::FrostEnvelope, payload_a)
    );
}

fn finish_from_encoder(decoder: &mut UrDecoder, enc: &mut UrEncoder) -> Option<UrMessage> {
    let limit = enc.fragment_count() * 3;
    for _ in 0..limit {
        if let Received::Complete(msg) = decoder.receive(enc.next_part().as_bytes()).unwrap() {
            return Some(msg);
        }
    }
    None
}

fn assert_other(decoder: &mut UrDecoder, part: &str) {
    assert_eq!(decoder.receive(part.as_bytes()), Err(UrError::OtherMessage));
}

#[test]
fn eight_distinct_foreign_parts_switch_even_with_duplicates() {
    let (payload_a, payload_b) = (make_payload(600, 85), make_payload(950, 86));
    let mut enc_a = UrEncoder::new(UrType::FrostEnvelope, &payload_a, 100).unwrap();
    let mut enc_b = UrEncoder::new(UrType::CryptoPsbt, &payload_b, 100).unwrap();
    let (total_a, total_b) = (enc_a.fragment_count(), enc_b.fragment_count());
    assert!(total_b >= SWITCH_AFTER_PARTS);

    let mut decoder = UrDecoder::new();
    let a1 = enc_a.next_part();
    assert_eq!(decoder.receive(a1.as_bytes()), partial(1, total_a));
    let first_b = enc_b.next_part();
    for _ in 0..3 {
        assert_other(&mut decoder, &first_b);
    }
    for _ in 1..(SWITCH_AFTER_PARTS - 1) {
        assert_other(&mut decoder, &enc_b.next_part());
        assert_other(&mut decoder, &first_b);
    }
    let eighth = enc_b.next_part();
    assert_eq!(decoder.receive(eighth.as_bytes()), partial(1, total_b));
    let expected = Some(UrMessage {
        ur_type: UrType::CryptoPsbt,
        payload: payload_b,
    });
    assert_eq!(finish_from_encoder(&mut decoder, &mut enc_b), expected);
}

#[test]
fn valid_foreign_single_fragment_multipart_completes_without_clearing_active() {
    let payload_a = make_payload(30, 87);
    let payload_b = make_payload(25, 88);
    let mut enc_a = UrEncoder::new(UrType::FrostEnvelope, &payload_a, 20).unwrap();
    let (a1, a2) = (enc_a.next_part(), enc_a.next_part());

    let msg_b = cbor_bytes(&payload_b);
    let crc_b = crc32(&msg_b);
    let cbor_b = forge_multipart_cbor(1, 1, msg_b.len() as u32, crc_b, &msg_b);
    let part_b = forge_multipart_ur(UrType::CryptoPsbt, "1-1", &cbor_b);

    let mut decoder = UrDecoder::new();
    assert_eq!(decoder.receive(a1.as_bytes()), partial(1, 2));
    assert_eq!(
        decoder.receive(part_b.as_bytes()),
        complete(UrType::CryptoPsbt, payload_b)
    );
    assert_eq!(
        decoder.receive(a2.as_bytes()),
        complete(UrType::FrostEnvelope, payload_a)
    );
}
