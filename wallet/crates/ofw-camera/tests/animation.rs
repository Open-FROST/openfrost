//! Exercise the public scanner with real QR modules and padded camera rows.
use ofw_camera::{Frames, Scanner};
use ofw_qr::qr::{EcLevel, QrCode, QUIET_ZONE};
use ofw_qr::ur::{UrEncoder, UrType};
use ofw_secret::Secret;

const SCALE: usize = 5;
const PAD: usize = 17;
const FRAGMENT: usize = 48;
const EXTRA_PASSES: usize = 8;
const FIRST_VERSION: u8 = 1;

fn show(frames: &Frames, text: &str) {
    let qr = QrCode::encode(text.as_bytes(), EcLevel::M, FIRST_VERSION).unwrap();
    let side = (qr.size() + 2 * QUIET_ZONE) * SCALE;
    let stride = side + PAD;
    let mut pixels = Secret::zeroed(stride * side);
    for (y, row) in pixels.as_mut_bytes().chunks_mut(stride).enumerate() {
        row[..side].fill(u8::MAX);
        let Some(my) = (y / SCALE).checked_sub(QUIET_ZONE) else {
            continue;
        };
        for mx in 0..qr.size() {
            if qr.is_dark(mx, my) {
                let x = (mx + QUIET_ZONE) * SCALE;
                row[x..x + SCALE].fill(0);
            }
        }
    }
    assert!(frames.offer(pixels.as_bytes(), side, side, stride));
}

#[test]
fn reassemble_an_animated_reply_with_a_missing_first_part() {
    let data = (0..=u8::MAX).collect::<Vec<_>>();
    let mut encoder = UrEncoder::new(UrType::FrostEnvelope, &data, FRAGMENT).unwrap();
    let count = encoder.fragment_count();
    assert!(count > 1);
    let frames = Frames::new().unwrap();
    let mut scanner = Scanner::new();
    // The first QR is replaced before the reader wakes up. Recover it from fountain parts.
    show(&frames, &encoder.next_part());
    for part in 1..count {
        show(&frames, &encoder.next_part());
        assert!(scanner.scan(&frames).is_none());
        assert_eq!(scanner.progress().parts_seen, part);
        assert_eq!(
            usize::from(scanner.progress().estimated_percent),
            100 * part / count
        );
    }
    for _ in 0..count * EXTRA_PASSES {
        show(&frames, &encoder.next_part());
        if let Some(message) = scanner.scan(&frames) {
            assert_eq!(message.ur_type, UrType::FrostEnvelope);
            assert_eq!(message.payload, data);
            assert_eq!(scanner.progress().estimated_percent, 100);
            return;
        }
    }
    panic!("fountain parts did not recover the dropped frame");
}

#[test]
fn discard_a_repeat_polled_after_completion_before_the_next_scan() {
    let mut encoder = UrEncoder::new(UrType::Psbt, b"single reply", FRAGMENT).unwrap();
    let frames = Frames::new().unwrap();
    let mut scanner = Scanner::new();
    let part = encoder.next_part();
    show(&frames, &part);
    let message = scanner.scan(&frames).unwrap();
    assert_eq!(message.ur_type, UrType::Psbt);
    assert_eq!(message.payload, b"single reply");
    show(&frames, &part);
    assert!(scanner.scan(&frames).is_none());
    scanner.reset();
    assert!(
        scanner.scan(&frames).is_none(),
        "stale repeat survived reset"
    );
}

#[test]
fn reset_discards_the_queued_repeat_and_accepts_a_fresh_frame() {
    let frames = Frames::new().unwrap();
    let mut scanner = Scanner::new();
    let old = UrEncoder::new(UrType::Psbt, b"one", FRAGMENT)
        .unwrap()
        .next_part();
    show(&frames, &old);
    assert!(scanner.scan(&frames).is_some());
    show(&frames, &old);
    scanner.reset();
    assert!(frames.read(|_, _, _| ()).is_none());
    show(&frames, &old);
    assert_eq!(scanner.scan(&frames).unwrap().payload, b"one");
    assert_eq!(scanner.progress().parts_seen, 1);
    let new = UrEncoder::new(UrType::Psbt, b"two", FRAGMENT)
        .unwrap()
        .next_part();
    show(&frames, &new);
    assert_eq!(scanner.scan(&frames).unwrap().payload, b"two");
}

#[test]
fn a_stale_part_after_reset_cannot_block_a_new_static_reply() {
    let frames = Frames::new().unwrap();
    let mut scanner = Scanner::new();
    let mut old = UrEncoder::new(UrType::Psbt, &[7; FRAGMENT], FRAGMENT).unwrap();
    let first = old.next_part();
    show(&frames, &first);
    assert!(scanner.scan(&frames).is_none());
    show(&frames, &old.next_part());
    assert!(scanner.scan(&frames).is_some());
    scanner.reset();
    show(&frames, &first);
    assert!(scanner.scan(&frames).is_none());
    assert_eq!(scanner.progress().estimated_percent, 50);
    let next = UrEncoder::new(UrType::Psbt, b"next", FRAGMENT)
        .unwrap()
        .next_part();
    assert!(scanner.scan(&frames).is_none());
    show(&frames, &next);
    assert_eq!(scanner.scan(&frames).unwrap().payload, b"next");
    assert_eq!(scanner.progress().parts_seen, 1);
    assert_eq!(scanner.progress().estimated_percent, 100);
}

#[test]
fn interleaved_animations_finish_in_order_and_reset_allows_a_repeat() {
    let frames = Frames::new().unwrap();
    let mut scanner = Scanner::new();
    let mut a = UrEncoder::new(UrType::Psbt, &[1; FRAGMENT], FRAGMENT).unwrap();
    let mut b = UrEncoder::new(UrType::Psbt, &[2; FRAGMENT], FRAGMENT).unwrap();
    let first = a.next_part();
    show(&frames, &first);
    assert!(scanner.scan(&frames).is_none());
    show(&frames, &b.next_part());
    assert!(scanner.scan(&frames).is_none());
    show(&frames, &a.next_part());
    assert_eq!(scanner.scan(&frames).unwrap().payload, [1; FRAGMENT]);
    show(&frames, &first);
    assert!(scanner.scan(&frames).is_none());
    show(&frames, &b.next_part());
    assert_eq!(scanner.scan(&frames).unwrap().payload, [2; FRAGMENT]);
    scanner.reset();
    let mut replay = UrEncoder::new(UrType::Psbt, &[2; FRAGMENT], FRAGMENT).unwrap();
    show(&frames, &replay.next_part());
    assert!(scanner.scan(&frames).is_none());
    show(&frames, &replay.next_part());
    assert_eq!(scanner.scan(&frames).unwrap().payload, [2; FRAGMENT]);
}
