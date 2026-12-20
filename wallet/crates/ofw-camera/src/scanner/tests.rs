use super::*;
use ofw_qr::ur::{UrEncoder, UrType};

const FRAGMENT: usize = 32;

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
fn reset_needs_a_different_reply_before_accepting_a_repeat() {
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
    assert!(scanner.receive(part.as_bytes()).is_none());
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
fn single_part_decoys_do_not_discard_an_active_animation() {
    let mut scanner = Scanner::new();
    let mut source = UrEncoder::new(UrType::FrostEnvelope, &[7; 50], FRAGMENT).unwrap();
    assert!(scanner.receive(source.next_part().as_bytes()).is_none());
    let before = scanner.progress();
    for kind in [UrType::FrostEnvelope, UrType::Psbt] {
        let other = UrEncoder::new(kind, b"unrelated", FRAGMENT)
            .unwrap()
            .next_part();
        assert!(scanner.receive(other.as_bytes()).is_none());
        assert_eq!(scanner.progress(), before);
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
    for _ in 0..repeat.fragment_count() {
        assert!(scanner.receive(repeat.next_part().as_bytes()).is_none());
    }
    assert_eq!(scanner.state(), State::Idle);
    assert_eq!(scanner.progress(), Progress::default());
}
