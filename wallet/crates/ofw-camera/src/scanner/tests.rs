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
fn deliver_static_qr_only_once_until_reset() {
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
    assert!(scanner.receive(part.as_bytes()).is_some());
}

#[test]
fn blank_frame_is_consumed_without_progress() {
    let frames = Frames::new();
    let mut scanner = Scanner::new();
    assert!(scanner.scan(&frames).is_none());
    assert!(frames.offer(&[0; 64 * 64], 64, 64, 64));
    assert!(scanner.scan(&frames).is_none());
    assert_eq!(scanner.progress(), Progress::default());
    assert!(frames.read(|_, _, _| ()).is_none());
}
