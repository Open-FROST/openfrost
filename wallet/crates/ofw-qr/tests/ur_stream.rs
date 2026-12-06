//! Integration tests covering lost parts, pure-part drop, reordered and duplicated streams,
//! case folding, message switching, single-part preemption and decoder reset behavior.

mod common_ur;

use common_ur::{cbor_bytes, crc32, forge_multipart_cbor, forge_multipart_ur, make_payload};
use ofw_qr::ur::{Progress, Received, UrDecoder, UrEncoder, UrMessage, UrType};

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

#[test]
fn switching_to_another_message_resets_progress() {
    let first = make_payload(600, 51);
    let second = make_payload(750, 52);
    let mut enc1 = UrEncoder::new(UrType::FrostEnvelope, &first, 100).unwrap();
    let mut enc2 = UrEncoder::new(UrType::CryptoPsbt, &second, 100).unwrap();

    let mut decoder = UrDecoder::new();
    assert_eq!(
        decoder.receive(enc1.next_part().as_bytes()),
        Ok(Received::Partial(Progress {
            fragments_known: 1,
            fragments_total: enc1.fragment_count(),
        }))
    );
    assert_eq!(
        decoder.receive(enc1.next_part().as_bytes()),
        Ok(Received::Partial(Progress {
            fragments_known: 2,
            fragments_total: enc1.fragment_count(),
        }))
    );

    // Switching to another message drops the previous progress and starts at 1 known fragment.
    assert_eq!(
        decoder.receive(enc2.next_part().as_bytes()),
        Ok(Received::Partial(Progress {
            fragments_known: 1,
            fragments_total: enc2.fragment_count(),
        }))
    );
    let rest: Vec<String> = (1..enc2.fragment_count())
        .map(|_| enc2.next_part())
        .collect();
    assert_eq!(
        decode_until_complete(&mut decoder, &rest),
        Some(UrMessage {
            ur_type: UrType::CryptoPsbt,
            payload: second,
        })
    );
}

#[test]
fn changing_fragment_length_within_same_message_starts_new_message() {
    // 98-byte payload -> 100-byte CBOR. Both fragment_len=50 and fragment_len=60 satisfy
    // seqLen == ceil(100 / fragment_len) == 2 with identical type, seqLen, messageLen, checksum.
    let payload = make_payload(98, 61);
    let message = cbor_bytes(&payload);
    assert_eq!(message.len(), 100);
    let checksum = crc32(&message);

    let frag_a1 = forge_multipart_cbor(1, 2, 100, checksum, &message[..50]);
    let mut frag_b2_bytes = message[60..].to_vec();
    frag_b2_bytes.resize(60, 0);
    let frag_b2 = forge_multipart_cbor(2, 2, 100, checksum, &frag_b2_bytes);
    let frag_b1 = forge_multipart_cbor(1, 2, 100, checksum, &message[..60]);

    let ur_a1 = forge_multipart_ur(UrType::Psbt, "1-2", &frag_a1);
    let ur_b2 = forge_multipart_ur(UrType::Psbt, "2-2", &frag_b2);
    let ur_b1 = forge_multipart_ur(UrType::Psbt, "1-2", &frag_b1);

    let mut decoder = UrDecoder::new();
    assert_eq!(
        decoder.receive(ur_a1.as_bytes()),
        Ok(Received::Partial(Progress {
            fragments_known: 1,
            fragments_total: 2,
        }))
    );
    // Changing data.len() from 50 to 60 changes message identity, resetting fragments_known to 1.
    assert_eq!(
        decoder.receive(ur_b2.as_bytes()),
        Ok(Received::Partial(Progress {
            fragments_known: 1,
            fragments_total: 2,
        }))
    );
    assert_eq!(
        decoder.receive(ur_b1.as_bytes()),
        Ok(Received::Complete(UrMessage {
            ur_type: UrType::Psbt,
            payload,
        }))
    );
}

#[test]
fn single_part_completes_immediately_and_clears_multipart_state() {
    let multi = make_payload(400, 71);
    let single = make_payload(25, 72);
    let mut enc_multi = UrEncoder::new(UrType::FrostEnvelope, &multi, 100).unwrap();
    let multi_parts: Vec<String> = (0..enc_multi.fragment_count())
        .map(|_| enc_multi.next_part())
        .collect();
    let mut enc_single = UrEncoder::new(UrType::Psbt, &single, 100).unwrap();
    assert!(enc_single.is_single_part());

    let mut decoder = UrDecoder::new();
    assert_eq!(
        decoder.receive(multi_parts[0].as_bytes()),
        Ok(Received::Partial(Progress {
            fragments_known: 1,
            fragments_total: multi_parts.len(),
        }))
    );
    // Single part completes immediately and clears the buffered multipart fragment 0.
    assert_eq!(
        decoder.receive(enc_single.next_part().as_bytes()),
        Ok(Received::Complete(UrMessage {
            ur_type: UrType::Psbt,
            payload: single,
        }))
    );
    // Feeding the remaining multipart parts without part 0 cannot complete from stale state.
    for (idx, part) in multi_parts[1..].iter().enumerate() {
        assert_eq!(
            decoder.receive(part.as_bytes()),
            Ok(Received::Partial(Progress {
                fragments_known: idx + 1,
                fragments_total: multi_parts.len(),
            }))
        );
    }

    // Manual reset also drops in-progress parts.
    decoder.reset();
    assert_eq!(
        decoder.receive(multi_parts[0].as_bytes()),
        Ok(Received::Partial(Progress {
            fragments_known: 1,
            fragments_total: multi_parts.len(),
        }))
    );
}
