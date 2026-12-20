//! Keep the first completion in reader order without losing other scans.

use super::*;
use ofw_qr::ur::{UrEncoder, UrType};

const FRAGMENT: usize = 32;
const SHORT: usize = 50;
const LONG: usize = 240;

fn parts(byte: u8, len: usize) -> Vec<String> {
    let mut enc = UrEncoder::new(UrType::Psbt, &vec![byte; len], FRAGMENT).unwrap();
    (0..enc.fragment_count()).map(|_| enc.next_part()).collect()
}

#[test]
fn equal_sized_animations_keep_the_first_seven_parts_in_either_order() {
    let (a, b, c) = (parts(1, LONG), parts(2, LONG), parts(3, 1));
    assert_eq!(b.len(), 8);
    for single_first in [false, true] {
        let mut scanner = Scanner::new();
        assert!(scanner.receive_frame(&a[..1]).is_none());
        for part in &b[..7] {
            assert!(scanner.receive_frame(&[part]).is_none());
        }
        let mut pair = [&b[7], &c[0]];
        if single_first {
            pair.reverse();
        }
        let reply = scanner.receive_frame(&pair).unwrap();
        if single_first {
            assert_eq!(reply.payload, [3]);
            assert_eq!(scanner.receive_frame(&pair).unwrap().payload, [2; LONG]);
        } else {
            assert_eq!(reply.payload, [2; LONG]);
        }
        assert!(scanner.receive_frame(&a[1..4]).is_none());
        assert!(scanner.receive_frame(&a[4..7]).is_none());
        assert_eq!(scanner.receive_frame(&a[7..]).unwrap().payload, [1; LONG]);
    }
}

#[test]
fn a_completed_repeat_cannot_hide_a_standalone_in_either_order() {
    let (a, b) = (parts(1, SHORT), parts(2, 1));
    for frame in [
        vec![&b[0], &a[1]],
        vec![&a[1], &b[0]],
        vec![&a[0], &b[0], &a[1]],
    ] {
        let mut scanner = Scanner::new();
        assert_eq!(scanner.receive_frame(&a).unwrap().payload, [1; SHORT]);
        assert!(scanner.receive_frame(&a[..1]).is_none());
        assert_eq!(scanner.receive_frame(&frame).unwrap().payload, [2]);
    }
}

#[test]
fn after_reset_the_first_standalone_wins_even_beside_a_repeat() {
    let (a, b) = (parts(1, SHORT), parts(2, 1));
    let mut scanner = Scanner::new();
    assert!(scanner.receive_frame(&a).is_some());
    scanner.reset();
    let frame = [&a[0], &b[0], &a[1]];
    assert_eq!(scanner.receive_frame(&frame).unwrap().payload, [2]);
    assert_eq!(scanner.receive_frame(&frame).unwrap().payload, [1; SHORT]);
}

#[test]
fn a_stale_part_after_reset_cannot_block_two_new_parts() {
    let (a, b) = (parts(7, SHORT), parts(9, SHORT));
    let mut scanner = Scanner::new();
    assert!(scanner.receive_frame(&a).is_some());
    scanner.reset();
    assert!(scanner.receive_frame(&a[..1]).is_none());
    assert!(scanner.receive_frame(&b[..1]).is_none());
    assert_eq!(scanner.receive_frame(&b[1..]).unwrap().payload, [9; SHORT]);
}

#[test]
fn alternating_animations_both_complete_without_replaying_parts() {
    let (a, b) = (parts(1, LONG), parts(2, LONG));
    for (first, second, byte) in [(&a, &b, 1), (&b, &a, 2)] {
        let mut scanner = Scanner::new();
        for (left, right) in first.iter().zip(second).take(first.len() - 1) {
            assert!(scanner.receive_frame(&[left]).is_none());
            assert!(scanner.receive_frame(&[right]).is_none());
        }
        assert_eq!(
            scanner.receive_frame(&first[7..]).unwrap().payload,
            [byte; LONG]
        );
        assert_eq!(scanner.progress().parts_seen, first.len());
        assert_eq!(
            scanner.receive_frame(&second[7..]).unwrap().payload,
            [3 - byte; LONG]
        );
        assert_eq!(scanner.progress().parts_seen, second.len());
    }
}

#[test]
fn reset_accepts_the_new_standalone_on_its_first_frame() {
    let (a, b) = (parts(1, SHORT), parts(2, 1));
    for final_frame in [[&a[1], &b[0]], [&b[0], &a[1]]] {
        let mut scanner = Scanner::new();
        assert!(scanner.receive_frame(&a).is_some());
        scanner.reset();
        assert!(scanner.receive_frame(&a[..1]).is_none());
        assert_eq!(scanner.receive_frame(&b).unwrap().payload, [2]);
        for _ in 1..7 {
            assert!(scanner.receive_frame(&b).is_none());
        }
        assert_eq!(
            scanner.receive_frame(&final_frame).unwrap().payload,
            [1; SHORT]
        );
    }
}

#[test]
fn the_same_payload_with_a_different_fragment_count_is_another_stream() {
    let mut scanner = Scanner::new();
    let a = parts(1, SHORT);
    assert_eq!(scanner.receive_frame(&a).unwrap().payload, [1; SHORT]);
    let mut b = UrEncoder::new(UrType::Psbt, &[1; SHORT], FRAGMENT / 2).unwrap();
    assert_ne!(a.len(), b.fragment_count());
    for _ in 1..b.fragment_count() {
        assert!(scanner.receive_frame(&[b.next_part()]).is_none());
    }
    assert_eq!(
        scanner.receive_frame(&[b.next_part()]).unwrap().payload,
        [1; SHORT]
    );
}

#[test]
fn a_part_of_another_width_cannot_capture_the_animation() {
    // The same 52-byte CBOR message in two 30-byte parts instead of two 26-byte parts.
    let wide = [
        "UR:PSBT/1-2/LPADAOCSEECYRNTYOEGAHDCKHDEYADADADADADADADADADADADADADADADADADADADADADADADADADADADADASZMRYJT",
        "UR:PSBT/2-2/LPAOAOCSEECYRNTYOEGAHDCKADADADADADADADADADADADADADADADADADADADADADADAEAEAEAEAEAEAEAEETDMFTCM",
    ];
    let real = parts(1, SHORT);
    for together in [false, true] {
        let mut scanner = Scanner::new();
        if together {
            assert!(scanner.receive_frame(&[wide[0], &real[0]]).is_none());
        } else {
            assert!(scanner.receive_frame(&wide[..1]).is_none());
            assert!(scanner.receive_frame(&real[..1]).is_none());
        }
        let reply = scanner.receive_frame(&real[1..]).expect("26-byte stream");
        assert_eq!(reply.payload, [1; SHORT]);
        assert_eq!(scanner.progress().streams, 1);
        let other = scanner.receive_frame(&wide[1..]).expect("30-byte stream");
        assert_eq!(other, reply);
        assert_eq!(scanner.progress().streams, 0);
    }
}

#[test]
fn two_repeating_replies_cannot_hide_a_third_completion() {
    let (a, b, c) = (parts(1, 1), parts(2, 1), parts(3, SHORT));
    let frame = [&a[0], &b[0], &c[1]];
    let mut scanner = Scanner::new();
    for _ in 0..2 {
        assert!(scanner.receive_frame(&c[..1]).is_none());
        assert_eq!(scanner.receive_frame(&frame).unwrap().payload, [1]);
        assert_eq!(scanner.receive_frame(&frame).unwrap().payload, [2]);
        assert_eq!(scanner.receive_frame(&frame).unwrap().payload, [3; SHORT]);
        assert!(scanner.receive_frame(&frame).is_none());
        assert_eq!(scanner.progress().parts_seen, 2);
        assert_eq!(scanner.progress().streams, 0);
        scanner.reset();
    }
}

#[test]
fn completed_animations_cannot_reclaim_slots_from_unfinished_scans() {
    let (a, b) = (parts(1, SHORT), parts(2, SHORT));
    let mut scanner = Scanner::new();
    assert!(scanner.receive_frame(&a).is_some());
    assert!(scanner.receive_frame(&b).is_some());
    let active: Vec<_> = (0..MAX_STREAMS)
        .map(|i| parts(3 + i as u8, SHORT))
        .collect();
    for stream in &active {
        assert!(scanner.receive_frame(&stream[..1]).is_none());
    }
    let before = scanner.progress();
    for (left, right) in a.iter().zip(&b) {
        assert!(scanner.receive_frame(&[left, right]).is_none());
        assert_eq!(scanner.progress(), before);
    }
    for (i, stream) in active.iter().enumerate() {
        let reply = scanner.receive_frame(&stream[1..]).unwrap();
        assert_eq!(reply.payload, [3 + i as u8; SHORT]);
    }
}

#[test]
fn one_full_frame_of_replies_stays_suppressed_until_a_key_ages_out() {
    let frame: Vec<_> = (0..scan::MAX_CODES_PER_FRAME)
        .map(|i| parts(i as u8, 1).remove(0))
        .collect();
    let mut scanner = Scanner::new();
    for i in 0..frame.len() {
        assert_eq!(scanner.receive_frame(&frame).unwrap().payload, [i as u8]);
    }
    assert!(scanner.receive_frame(&frame).is_none());
    // Refresh the first key. The next completion should displace the second.
    assert!(scanner.receive_frame(&frame[..1]).is_none());
    assert!(scanner.receive_frame(&parts(99, 1)).is_some());
    assert!(scanner.receive_frame(&frame[..1]).is_none());
    assert_eq!(scanner.receive_frame(&frame[1..2]).unwrap().payload, [1]);
}
