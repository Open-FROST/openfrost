use super::*;
use ofw_qr::ur::{UrEncoder, UrType};

const FRAGMENT: usize = 32;

impl Scanner {
    fn receive(&mut self, part: &[u8]) -> Option<UrMessage> {
        self.receive_frame(&[part])
    }
}

#[test]
fn count_accepted_parts_but_estimate_from_solved_fragments() {
    let mut scanner = Scanner::new();
    let mut encoder = UrEncoder::new(UrType::CryptoPsbt, &[42; 90], FRAGMENT).unwrap();
    let count = encoder.fragment_count();
    assert!(count > 1);
    let first = encoder.next_part();
    assert!(scanner.receive(first.as_bytes()).is_none());
    let percent = (100 / count) as u8;
    assert_eq!(scanner.progress().parts_seen, 1);
    assert_eq!(scanner.progress().estimated_percent, percent);
    assert!(scanner.receive(b"not a UR").is_none());
    assert!(scanner.receive(b"UR:PSBT/1-2/INVALID").is_none());
    assert!(scanner.receive(first.as_bytes()).is_none());
    assert_eq!(scanner.progress().parts_seen, 2);
    assert_eq!(scanner.progress().estimated_percent, percent);
    for _ in 1..count - 1 {
        assert!(scanner.receive(encoder.next_part().as_bytes()).is_none());
    }
    let message = scanner.receive(encoder.next_part().as_bytes()).unwrap();
    assert_eq!(message.ur_type, UrType::CryptoPsbt);
    assert_eq!(message.payload, [42; 90]);
    assert_eq!(scanner.progress().estimated_percent, 100);
    assert_eq!(scanner.progress().parts_seen, count + 1);
}

#[test]
fn reset_allows_the_same_reply_and_type_distinguishes_the_next() {
    let mut scanner = Scanner::new();
    let mut encoder = UrEncoder::new(UrType::FrostEnvelope, b"single", FRAGMENT).unwrap();
    let part = encoder.next_part();
    let message = scanner.receive(part.as_bytes()).unwrap();
    assert_eq!(message.ur_type, UrType::FrostEnvelope);
    assert_eq!(message.payload, b"single");
    assert!(scanner.receive(part.as_bytes()).is_none());
    assert_eq!(scanner.progress().parts_seen, 1);
    scanner.reset();
    assert_eq!(scanner.progress(), Progress::default());
    assert_eq!(scanner.receive(part.as_bytes()).unwrap(), message);
    let other = UrEncoder::new(UrType::Psbt, b"single", FRAGMENT)
        .unwrap()
        .next_part();
    assert!(scanner.receive(other.as_bytes()).is_some());
    scanner.reset();
    assert!(scanner.receive(part.as_bytes()).is_some());
}

#[test]
fn blank_frame_is_consumed_without_progress() {
    let frames = Frames::new().unwrap();
    let mut scanner = Scanner::new();
    assert!(scanner.scan(&frames).is_none());
    assert!(frames.offer(&[0; 64 * 64], 64, 64, 64));
    assert!(scanner.scan(&frames).is_none());
    assert_eq!(scanner.progress(), Progress::default());
    assert!(frames.read(|_, _, _| ()).is_none());
}

#[test]
fn standalone_completions_leave_the_animation_intact() {
    let mut scanner = Scanner::new();
    let mut source = UrEncoder::new(UrType::FrostEnvelope, &[7; 50], FRAGMENT).unwrap();
    assert!(scanner.receive(source.next_part().as_bytes()).is_none());
    for kind in [UrType::FrostEnvelope, UrType::Psbt] {
        let other = UrEncoder::new(kind, b"unrelated", FRAGMENT)
            .unwrap()
            .next_part();
        assert_eq!(scanner.receive(other.as_bytes()).unwrap().ur_type, kind);
        assert_eq!(scanner.progress().parts_seen, 1);
        assert_eq!(scanner.state(), State::Complete);
    }
    assert_eq!(
        scanner
            .receive(source.next_part().as_bytes())
            .unwrap()
            .payload,
        [7; 50]
    );
}

#[test]
fn only_a_decoder_reset_clears_partial_progress() {
    // Two 16-byte fragments of CBOR bytes 0..30 with valid part checksums.
    // The declared message checksum differs by one bit.
    let first = b"UR:PSBT/1-2/LPADAOCSCXCYVSGYJZDSGDHDCKAEADAOAXAAAHAMATAYASBKBDBNBTMESBHKFN";
    let last = b"UR:PSBT/2-2/LPAOAOCSCXCYVSGYJZDSGDBABSBEBYBGBWBBBZCMCHCSCFCYCWCECANTVYWSUT";
    let mut scanner = Scanner::new();
    assert!(scanner.receive(first).is_none());
    assert_eq!(scanner.progress().estimated_percent, 50);
    assert!(scanner.receive(b"ur:psbt/bad").is_none());
    assert_eq!(scanner.progress().estimated_percent, 50);
    assert!(scanner.receive(last).is_none());
    assert_eq!(scanner.progress(), Progress::default());
    assert!(scanner.receive(first).is_none());
    assert_eq!(scanner.progress().parts_seen, 1);
    scanner.reset();
    assert_eq!(scanner.progress(), Progress::default());
}

#[test]
fn transition_from_idle_to_collecting_to_complete_and_back() {
    let mut scanner = Scanner::new();
    let mut source = UrEncoder::new(UrType::Psbt, &[7; 50], FRAGMENT).unwrap();
    assert_eq!(scanner.state(), State::Idle);
    assert!(scanner.receive(source.next_part().as_bytes()).is_none());
    assert_eq!(scanner.state(), State::Collecting);
    assert!(scanner.receive(source.next_part().as_bytes()).is_some());
    assert_eq!(scanner.state(), State::Complete);
    scanner.reset();
    assert_eq!(scanner.state(), State::Idle);
    let mut repeat = UrEncoder::new(UrType::Psbt, &[7; 50], FRAGMENT).unwrap();
    assert_eq!(scanner.progress(), Progress::default());
    assert!(scanner.receive(repeat.next_part().as_bytes()).is_none());
    assert_eq!(scanner.state(), State::Collecting);
    assert!(scanner.receive(repeat.next_part().as_bytes()).is_some());
    assert_eq!(scanner.state(), State::Complete);
}

// A one-fragment multipart encoding of the byte string "next".
const ONE_FRAGMENT: &[u8] = b"UR:PSBT/1-1/LPADADAHCYGLFTSWQZFEFYJTIHKSJYRDOEJZGY";

#[test]
fn a_stray_part_cannot_block_a_one_fragment_reply() {
    let mut scanner = Scanner::new();
    let mut source = UrEncoder::new(UrType::FrostEnvelope, &[7; 50], FRAGMENT).unwrap();
    assert!(scanner.receive(source.next_part().as_bytes()).is_none());
    assert_eq!(scanner.receive(ONE_FRAGMENT).unwrap().payload, b"next");
    assert_eq!(scanner.state(), State::Complete);
    assert_eq!(
        scanner
            .receive(source.next_part().as_bytes())
            .unwrap()
            .payload,
        [7; 50]
    );
}

#[test]
fn a_repeated_previous_reply_cannot_replace_an_animation() {
    let mut scanner = Scanner::new();
    assert_eq!(scanner.receive(ONE_FRAGMENT).unwrap().payload, b"next");
    let mut source = UrEncoder::new(UrType::FrostEnvelope, &[7; 50], FRAGMENT).unwrap();
    assert!(scanner.receive(source.next_part().as_bytes()).is_none());
    for _ in 0..10 {
        assert!(scanner.receive(ONE_FRAGMENT).is_none());
    }
    assert_eq!(scanner.progress().estimated_percent, 50);
    assert_eq!(
        scanner
            .receive(source.next_part().as_bytes())
            .unwrap()
            .payload,
        [7; 50]
    );
}

#[test]
fn duplicates_and_two_standalone_encodings_only_deliver_once() {
    let mut scanner = Scanner::new();
    let mut source = UrEncoder::new(UrType::FrostEnvelope, &[7; 50], FRAGMENT).unwrap();
    let stale = source.next_part();
    assert!(scanner.receive(stale.as_bytes()).is_none());
    let single = UrEncoder::new(UrType::Psbt, b"next", FRAGMENT)
        .unwrap()
        .next_part();
    let codes = [ONE_FRAGMENT, stale.as_bytes(), single.as_bytes()];
    assert_eq!(scanner.receive_frame(&codes).unwrap().payload, b"next");
    assert!(scanner.receive_frame(&codes).is_none());
    assert_eq!(scanner.progress().parts_seen, 2);
    assert!(scanner.receive(source.next_part().as_bytes()).is_some());
}

#[test]
fn the_first_completion_in_reader_order_wins() {
    for single_first in [false, true] {
        let mut scanner = Scanner::new();
        let mut source = UrEncoder::new(UrType::Psbt, &[7; 90], FRAGMENT).unwrap();
        assert!(scanner.receive(source.next_part().as_bytes()).is_none());
        assert!(scanner.receive(source.next_part().as_bytes()).is_none());
        let last = source.next_part();
        let mut codes = [last.as_bytes(), ONE_FRAGMENT];
        if single_first {
            codes.reverse();
        }
        let reply = scanner.receive_frame(&codes).unwrap();
        if single_first {
            assert_eq!(reply.payload, b"next");
            assert_eq!(scanner.receive_frame(&codes).unwrap().payload, [7; 90]);
        } else {
            assert_eq!(reply.payload, [7; 90]);
            assert_eq!(scanner.receive_frame(&codes).unwrap().payload, b"next");
        }
    }
}

#[test]
fn a_standalone_reply_wins_even_after_repeated_stale_parts() {
    let mut scanner = Scanner::new();
    let mut source = UrEncoder::new(UrType::Psbt, &[7; 50], FRAGMENT).unwrap();
    let first = source.next_part();
    assert!(scanner.receive(first.as_bytes()).is_none());
    for _ in 0..10 {
        assert!(scanner.receive(first.as_bytes()).is_none());
    }
    assert_eq!(scanner.receive(ONE_FRAGMENT).unwrap().payload, b"next");
}
