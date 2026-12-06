//! Integration tests covering lost parts, pure-part drop, reordered and duplicated streams,
//! case folding, foreign-part rejection, delayed switching, single-part scans and reset behavior.

mod common_ur;

use common_ur::{cbor_bytes, crc32, forge_multipart_cbor, forge_multipart_ur, make_payload};
use ofw_qr::ur::{
    Progress, Received, UrDecoder, UrEncoder, UrError, UrMessage, UrType, SWITCH_AFTER_PARTS,
};

fn decode_until_complete(decoder: &mut UrDecoder, parts: &[String]) -> Option<UrMessage> {
    for part in parts {
        if let Received::Complete(msg) = decoder.receive(part.as_bytes()).unwrap() {
            return Some(msg);
        }
    }
    None
}

#[test]
fn recovers_when_every_third_part_is_dropped() {
    let payload = make_payload(2_200, 11);
    let mut encoder = UrEncoder::new(UrType::FrostEnvelope, &payload, 100).unwrap();
    let count = encoder.fragment_count();
    let parts: Vec<String> = (0..count * 4)
        .map(|_| encoder.next_part())
        .enumerate()
        .filter(|(i, _)| i % 3 != 0)
        .map(|(_, p)| p)
        .collect();

    let mut decoder = UrDecoder::new();
    let decoded = decode_until_complete(&mut decoder, &parts);
    assert_eq!(
        decoded,
        Some(UrMessage {
            ur_type: UrType::FrostEnvelope,
            payload,
        })
    );
}

#[test]
fn recovers_from_mixed_parts_only_when_all_pure_parts_are_dropped() {
    let payload = make_payload(1_500, 22);
    let mut encoder = UrEncoder::new(UrType::CryptoPsbt, &payload, 100).unwrap();
    let seq_len = encoder.fragment_count();
    assert!(seq_len > 5);

    // Discard all `seq_len` pure parts so recovery depends solely on rateless mixed parts.
    for _ in 0..seq_len {
        let _ = encoder.next_part();
    }
    let mixed_parts: Vec<String> = (0..seq_len * 6).map(|_| encoder.next_part()).collect();

    let mut decoder = UrDecoder::new();
    let decoded = decode_until_complete(&mut decoder, &mixed_parts);
    assert_eq!(
        decoded,
        Some(UrMessage {
            ur_type: UrType::CryptoPsbt,
            payload,
        })
    );
}

#[test]
fn recovers_from_reversed_and_permuted_part_streams() {
    let payload = make_payload(1_800, 33);
    let mut encoder = UrEncoder::new(UrType::Psbt, &payload, 100).unwrap();
    let seq_len = encoder.fragment_count();
    let base_parts: Vec<String> = (0..seq_len * 3).map(|_| encoder.next_part()).collect();

    // Reversed stream.
    let mut reversed = base_parts.clone();
    reversed.reverse();
    let mut decoder = UrDecoder::new();
    assert_eq!(
        decode_until_complete(&mut decoder, &reversed),
        Some(UrMessage {
            ur_type: UrType::Psbt,
            payload: payload.clone(),
        })
    );

    // Fixed coprime stride permutation (`(i * 17 + 5) % len`, gcd(17, len) == 1).
    let n = base_parts.len();
    let stride = if n.is_multiple_of(17) { 19 } else { 17 };
    let permuted: Vec<String> = (0..n)
        .map(|i| base_parts[(i * stride + 5) % n].clone())
        .collect();
    let mut decoder2 = UrDecoder::new();
    assert_eq!(
        decode_until_complete(&mut decoder2, &permuted),
        Some(UrMessage {
            ur_type: UrType::Psbt,
            payload,
        })
    );
}

#[test]
fn duplicated_parts_and_case_variations_decode_cleanly() {
    let payload = make_payload(600, 44);
    let mut encoder = UrEncoder::new(UrType::FrostEnvelope, &payload, 100).unwrap();
    let seq_len = encoder.fragment_count();
    let parts: Vec<String> = (0..seq_len).map(|_| encoder.next_part()).collect();

    let mut decoder = UrDecoder::new();
    for (idx, part) in parts.iter().enumerate() {
        let lower = part.to_ascii_lowercase();
        let mixed = format!("Ur:{}", &part[3..]);
        if idx + 1 < seq_len {
            let expected = Progress {
                fragments_known: idx + 1,
                fragments_total: seq_len,
            };
            assert_eq!(
                decoder.receive(part.as_bytes()),
                Ok(Received::Partial(expected))
            );
            // Consecutive duplicates in lower and mixed case return the same progress.
            assert_eq!(
                decoder.receive(lower.as_bytes()),
                Ok(Received::Partial(expected))
            );
            assert_eq!(
                decoder.receive(mixed.as_bytes()),
                Ok(Received::Partial(expected))
            );
            // Non-consecutive duplicate of part 0 also preserves progress.
            assert_eq!(
                decoder.receive(parts[0].as_bytes()),
                Ok(Received::Partial(expected))
            );
        } else {
            assert_eq!(
                decoder.receive(lower.as_bytes()),
                Ok(Received::Complete(UrMessage {
                    ur_type: UrType::FrostEnvelope,
                    payload: payload.clone(),
                }))
            );
        }
    }
}

fn partial(known: usize, total: usize) -> Result<Received, UrError> {
    Ok(Received::Partial(Progress {
        fragments_known: known,
        fragments_total: total,
    }))
}

fn msg(ur_type: UrType, payload: Vec<u8>) -> UrMessage {
    UrMessage { ur_type, payload }
}

fn feed_foreign(decoder: &mut UrDecoder, enc: &mut UrEncoder, count: usize) {
    for _ in 0..count {
        assert_eq!(
            decoder.receive(enc.next_part().as_bytes()),
            Err(UrError::OtherMessage)
        );
    }
}

#[test]
fn alternating_foreign_parts_return_other_message_and_complete_active() {
    let (first, second) = (make_payload(600, 51), make_payload(750, 52));
    let mut enc_a = UrEncoder::new(UrType::FrostEnvelope, &first, 100).unwrap();
    let mut enc_b = UrEncoder::new(UrType::CryptoPsbt, &second, 100).unwrap();
    let mut decoder = UrDecoder::new();
    let mut completed = None;
    for step in 0..enc_a.fragment_count() {
        match decoder.receive(enc_a.next_part().as_bytes()).unwrap() {
            Received::Complete(done) => {
                completed = Some(done);
                break;
            }
            Received::Partial(p) => assert_eq!(p.fragments_known, step + 1),
        }
        feed_foreign(&mut decoder, &mut enc_b, 1);
    }
    assert_eq!(completed, Some(msg(UrType::FrostEnvelope, first)));
}

#[test]
fn eight_consecutive_foreign_parts_switch_and_complete_new_message() {
    let (first, second) = (make_payload(600, 53), make_payload(950, 54));
    let mut enc_a = UrEncoder::new(UrType::FrostEnvelope, &first, 100).unwrap();
    let mut enc_b = UrEncoder::new(UrType::CryptoPsbt, &second, 100).unwrap();
    let (total_a, total_b) = (enc_a.fragment_count(), enc_b.fragment_count());
    assert!(total_b >= SWITCH_AFTER_PARTS);

    let mut decoder = UrDecoder::new();
    let a1 = enc_a.next_part();
    assert_eq!(decoder.receive(a1.as_bytes()), partial(1, total_a));
    // Seven foreign parts keep A active, and an active part resets the switch streak.
    feed_foreign(&mut decoder, &mut enc_b, SWITCH_AFTER_PARTS - 1);
    assert_eq!(decoder.receive(a1.as_bytes()), partial(1, total_a));
    // A fresh eighth part after the active part starts a new streak. A stale streak would switch.
    let fresh = enc_b.next_part();
    assert_eq!(
        decoder.receive(fresh.as_bytes()),
        Err(UrError::OtherMessage)
    );
    assert_eq!(decoder.receive(a1.as_bytes()), partial(1, total_a));

    let mut enc_b2 = UrEncoder::new(UrType::CryptoPsbt, &second, 100).unwrap();
    feed_foreign(&mut decoder, &mut enc_b2, SWITCH_AFTER_PARTS - 1);
    let eighth = enc_b2.next_part();
    assert_eq!(decoder.receive(eighth.as_bytes()), partial(1, total_b));
    let rest: Vec<String> = (0..total_b * 3).map(|_| enc_b2.next_part()).collect();
    assert_eq!(
        decode_until_complete(&mut decoder, &rest),
        Some(msg(UrType::CryptoPsbt, second))
    );
}

#[test]
fn changed_fragment_length_returns_other_message_and_keeps_progress() {
    // 98-byte payload -> 100-byte CBOR. Both fragment lengths 50 and 60 satisfy seqLen == 2.
    let payload = make_payload(98, 61);
    let message = cbor_bytes(&payload);
    let crc = crc32(&message);
    let cbor_a1 = forge_multipart_cbor(1, 2, 100, crc, &message[..50]);
    let cbor_a2 = forge_multipart_cbor(2, 2, 100, crc, &message[50..]);
    let mut frag_b2 = message[60..].to_vec();
    frag_b2.resize(60, 0);
    let cbor_b2 = forge_multipart_cbor(2, 2, 100, crc, &frag_b2);

    let mut decoder = UrDecoder::new();
    let ur_a1 = forge_multipart_ur(UrType::Psbt, "1-2", &cbor_a1);
    let ur_a2 = forge_multipart_ur(UrType::Psbt, "2-2", &cbor_a2);
    let ur_b2 = forge_multipart_ur(UrType::Psbt, "2-2", &cbor_b2);
    assert_eq!(decoder.receive(ur_a1.as_bytes()), partial(1, 2));
    assert_eq!(
        decoder.receive(ur_b2.as_bytes()),
        Err(UrError::OtherMessage)
    );
    let done = Ok(Received::Complete(msg(UrType::Psbt, payload)));
    assert_eq!(decoder.receive(ur_a2.as_bytes()), done);
}

#[test]
fn forged_single_fragment_multipart_keeps_active_scan() {
    let payload = vec![0xaa; 30];
    let mut enc = UrEncoder::new(UrType::Psbt, &payload, 20).unwrap();
    let (part1, part2) = (enc.next_part(), enc.next_part());
    let forged = b"UR:PSBT/1-1/LPADADADCYOXUEPLCAFPFZAYDYIOGU";

    let mut decoder = UrDecoder::new();
    assert_eq!(decoder.receive(part1.as_bytes()), partial(1, 2));
    for _ in 0..SWITCH_AFTER_PARTS {
        assert_eq!(decoder.receive(forged), Err(UrError::Malformed));
    }
    let done = Ok(Received::Complete(msg(UrType::Psbt, payload)));
    assert_eq!(decoder.receive(part2.as_bytes()), done);
}

#[test]
fn single_part_completes_without_clearing_multipart_state() {
    let (multi, single) = (make_payload(400, 71), make_payload(25, 72));
    let mut enc_m = UrEncoder::new(UrType::FrostEnvelope, &multi, 100).unwrap();
    let parts: Vec<String> = (0..enc_m.fragment_count())
        .map(|_| enc_m.next_part())
        .collect();
    let mut enc_s = UrEncoder::new(UrType::Psbt, &single, 100).unwrap();
    assert!(enc_s.is_single_part());

    let mut decoder = UrDecoder::new();
    let one = partial(1, parts.len());
    assert_eq!(decoder.receive(parts[0].as_bytes()), one);
    let done_s = Ok(Received::Complete(msg(UrType::Psbt, single)));
    assert_eq!(decoder.receive(enc_s.next_part().as_bytes()), done_s);
    assert_eq!(
        decode_until_complete(&mut decoder, &parts[1..]),
        Some(msg(UrType::FrostEnvelope, multi))
    );
    assert_eq!(decoder.receive(parts[0].as_bytes()), one);
    decoder.reset();
    assert_eq!(decoder.receive(parts[1].as_bytes()), one);
}
