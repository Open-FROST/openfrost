//! Progress, isolation and replacement under a changing set of animations.

use super::*;
use ofw_qr::ur::{UrEncoder, UrType};

const FRAGMENT: usize = 32;
const SHORT: usize = 50;
const LONG: usize = 240;

fn animation(byte: u8, size: usize) -> UrEncoder {
    UrEncoder::new(UrType::Psbt, &vec![byte; size], FRAGMENT).unwrap()
}

fn feed(scanner: &mut Scanner, source: &mut UrEncoder) -> Option<UrMessage> {
    scanner.receive_frame(&[source.next_part()])
}

#[test]
fn a_stream_that_keeps_advancing_survives_key_churn() {
    let mut scanner = Scanner::new();
    let data = [0x42; 4096];
    let mut real = UrEncoder::new(UrType::Psbt, &data, FRAGMENT).unwrap();
    let count = real.fragment_count();
    for step in 0..count - 1 {
        assert!(feed(&mut scanner, &mut real).is_none());
        for index in 0..MAX_STREAMS - 1 {
            let n = (MAX_STREAMS - 1) * step + index;
            let mut noise = animation(n as u8, SHORT + n / 256);
            assert!(feed(&mut scanner, &mut noise).is_none());
            assert_eq!(scanner.progress().streams, (n + 2).min(MAX_STREAMS));
        }
    }
    assert_eq!(feed(&mut scanner, &mut real).unwrap().payload, data);
    assert_eq!(scanner.progress().parts_seen, count);
    assert_eq!(scanner.progress().streams, MAX_STREAMS - 1);
}

#[test]
fn a_repeated_part_does_not_rescue_the_oldest_stream() {
    let mut scanner = Scanner::new();
    let mut sources: Vec<_> = (0..=MAX_STREAMS)
        .map(|i| animation(i as u8, SHORT))
        .collect();
    let first = sources[0].next_part();
    assert!(scanner.receive_frame(&[&first]).is_none());
    for source in &mut sources[1..MAX_STREAMS] {
        assert!(feed(&mut scanner, source).is_none());
    }
    assert!(scanner.receive_frame(&[&first]).is_none());
    assert!(feed(&mut scanner, &mut sources[MAX_STREAMS]).is_none());
    assert_eq!(scanner.progress().streams, MAX_STREAMS);
    assert_eq!(
        feed(&mut scanner, &mut sources[1]).unwrap().payload,
        [1; SHORT]
    );
    assert!(feed(&mut scanner, &mut sources[0]).is_none());
    assert_eq!(scanner.receive_frame(&[first]).unwrap().payload, [0; SHORT]);
}

#[test]
fn malformed_parts_and_standalone_results_cannot_evict_an_animation() {
    let mut scanner = Scanner::new();
    let mut sources: Vec<_> = (0..MAX_STREAMS)
        .map(|i| animation(i as u8, SHORT))
        .collect();
    for source in &mut sources {
        assert!(feed(&mut scanner, source).is_none());
    }
    let before = scanner.progress();
    for bad in [
        "UR:PSBT/1-2/INVALID",
        "UR:PSBT/1-1/LPADADADCYOXUEPLCAFPFZAYDYIOGU",
    ] {
        assert!(scanner.receive_frame(&[bad]).is_none());
        assert_eq!(scanner.progress(), before);
    }
    assert_eq!(
        feed(&mut scanner, &mut animation(8, 1)).unwrap().payload,
        [8]
    );
    assert_eq!(scanner.progress().streams, MAX_STREAMS);
    for (i, source) in sources.iter_mut().enumerate() {
        assert_eq!(
            feed(&mut scanner, source).unwrap().payload,
            [i as u8; SHORT]
        );
    }
    assert_eq!(scanner.progress().streams, 0);
}

#[test]
fn display_the_best_fraction_and_count_only_its_sightings() {
    let mut scanner = Scanner::new();
    let (mut a, mut b) = (animation(1, LONG), animation(2, SHORT));
    let first = a.next_part();
    assert!(scanner.receive_frame(&[&first]).is_none());
    assert!(feed(&mut scanner, &mut b).is_none());
    assert!(scanner.receive_frame(&[&first]).is_none());
    assert_eq!(
        scanner.progress(),
        Progress {
            parts_seen: 1,
            estimated_percent: 50,
            streams: 2
        }
    );
    for _ in 1..4 {
        assert!(feed(&mut scanner, &mut a).is_none());
    }
    // A now ties B and has made progress more recently.
    assert_eq!(
        scanner.progress(),
        Progress {
            parts_seen: 5,
            estimated_percent: 50,
            streams: 2
        }
    );
    assert!(feed(&mut scanner, &mut a).is_none());
    assert_eq!(scanner.progress().estimated_percent, 62);
}

#[test]
fn completed_parts_are_ignored_while_another_stream_advances() {
    let mut scanner = Scanner::new();
    let mut a = animation(1, SHORT);
    let mut b = animation(2, SHORT);
    let repeated = a.next_part();
    assert!(scanner.receive_frame(&[&repeated]).is_none());
    assert!(feed(&mut scanner, &mut a).is_some());
    assert!(feed(&mut scanner, &mut b).is_none());
    assert_eq!(scanner.state(), State::Collecting);
    let before = scanner.progress();
    assert_eq!(before.streams, 1);
    for _ in 0..12 {
        assert!(scanner.receive_frame(&[&repeated]).is_none());
        assert!(feed(&mut scanner, &mut a).is_none());
    }
    assert_eq!(scanner.progress(), before);
    assert_eq!(feed(&mut scanner, &mut b).unwrap().payload, [2; SHORT]);
}

#[test]
fn reset_forgets_all_partial_decoders_and_completed_keys() {
    let mut scanner = Scanner::new();
    let mut a = animation(1, SHORT);
    let mut b = animation(2, SHORT);
    let complete = animation(3, 1).next_part();
    assert!(feed(&mut scanner, &mut a).is_none());
    assert!(feed(&mut scanner, &mut b).is_none());
    assert!(scanner.receive_frame(&[&complete]).is_some());
    assert_eq!(scanner.progress().streams, 2);
    scanner.reset();
    assert_eq!(scanner.state(), State::Idle);
    assert_eq!(scanner.progress(), Progress::default());
    assert!(scanner.receive_frame(&[complete]).is_some());
    assert!(feed(&mut scanner, &mut a).is_none());
    assert!(feed(&mut scanner, &mut b).is_none());
    assert_eq!(scanner.progress().streams, 2);
}

// Valid part checksums but a bad message checksum.
const BAD_FIRST: &[u8] =
    b"UR:PSBT/1-2/LPADAOCSCXCYVSGYJZDSGDHDCKAEADAOAXAAAHAMATAYASBKBDBNBTMESBHKFN";
const BAD_LAST: &[u8] =
    b"UR:PSBT/2-2/LPAOAOCSCXCYVSGYJZDSGDBABSBEBYBGBWBBBZCMCHCSCFCYCWCECANTVYWSUT";

#[test]
fn reassembly_failure_only_removes_the_corrupt_stream() {
    let mut scanner = Scanner::new();
    let mut b = animation(2, SHORT);
    assert!(feed(&mut scanner, &mut b).is_none());
    let before = scanner.progress();
    assert!(scanner.receive_frame(&[BAD_FIRST]).is_none());
    assert_eq!(scanner.progress().streams, 2);
    assert!(scanner.receive_frame(&[BAD_LAST]).is_none());
    assert_eq!(scanner.progress(), before);
    assert_eq!(feed(&mut scanner, &mut b).unwrap().payload, [2; SHORT]);
}

#[test]
fn a_new_mixed_equation_refreshes_a_stream_without_solving_a_fragment() {
    let mut real = animation(1, LONG);
    let first = real.next_part();
    for _ in 1..real.fragment_count() {
        real.next_part();
    }
    let mut scanner = Scanner::new();
    assert!(scanner.receive_frame(&[&first]).is_none());
    for tag in 2..=MAX_STREAMS {
        assert!(feed(&mut scanner, &mut animation(tag as u8, LONG)).is_none());
    }
    let mixed = (0..32)
        .map(|_| real.next_part())
        .find(|text| {
            let mut decoder = UrDecoder::new();
            decoder.receive(first.as_bytes()).unwrap();
            decoder.receive(text.as_bytes()).unwrap();
            decoder.mixed_store_len() == 1
        })
        .unwrap();
    assert!(scanner.receive_frame(&[mixed]).is_none());
    assert_eq!(scanner.progress().estimated_percent, 12);
    assert_eq!(scanner.progress().parts_seen, 2);
    assert!(feed(&mut scanner, &mut animation(8, LONG)).is_none());
    assert!(scanner.receive_frame(&[first]).is_none());
    // The first stream survived eviction. It now has two sightings of the first part and one mixed part.
    assert!(scanner.streams.iter().any(|stream| stream.parts_seen == 3));
}

#[test]
fn compare_exact_fractions_even_when_both_display_zero_percent() {
    let mut scanner = Scanner::new();
    let (mut a, mut b) = (animation(1, 4096), animation(2, 8192));
    let first = a.next_part();
    assert!(scanner.receive_frame(&[&first]).is_none());
    assert!(scanner.receive_frame(&[&first]).is_none());
    assert!(feed(&mut scanner, &mut b).is_none());
    assert_eq!(scanner.progress().estimated_percent, 0);
    assert_eq!(scanner.progress().parts_seen, 2);
}

#[test]
fn failed_reassembly_preserves_the_last_winner() {
    for (size, another_active) in [(1, false), (SHORT, true)] {
        let mut scanner = Scanner::new();
        let mut other = animation(2, SHORT);
        let mut winner = animation(1, size);
        if another_active {
            assert!(feed(&mut scanner, &mut other).is_none());
        }
        assert!(scanner.receive_frame(&[BAD_FIRST]).is_none());
        for _ in 1..winner.fragment_count() {
            assert!(feed(&mut scanner, &mut winner).is_none());
        }
        assert!(feed(&mut scanner, &mut winner).is_some());
        let mut expected = scanner.progress();
        expected.streams -= 1;
        assert!(scanner.receive_frame(&[BAD_LAST]).is_none());
        assert_eq!(scanner.state(), State::Complete);
        assert_eq!(scanner.progress(), expected);
        assert!(feed(&mut scanner, &mut winner).is_none());
        if another_active {
            assert_eq!(feed(&mut scanner, &mut other).unwrap().payload, [2; SHORT]);
        }
    }
}

#[test]
fn a_nonconsecutive_repeat_can_supply_a_new_equation() {
    let mut scanner = Scanner::new();
    let mut source = animation(1, 100);
    let parts: Vec<_> = (1..=11).map(|_| source.next_part()).collect();
    for seq in [8, 11, 5] {
        assert!(scanner.receive_frame(&[&parts[seq - 1]]).is_none());
    }
    assert_eq!(scanner.streams[0].decoder.mixed_store_len(), 3);
    let original = scanner.streams[0].key;
    assert!(feed(&mut scanner, &mut animation(2, SHORT)).is_none());
    // Repeating part 5 changes nothing. With the intervening equations,
    // part 8 now reduces to a fourth equation and refreshes this stream.
    assert!(scanner.receive_frame(&[&parts[4]]).is_none());
    assert_eq!(scanner.streams[0].key, original);
    assert!(scanner.receive_frame(&[&parts[7]]).is_none());
    assert_eq!(scanner.streams[1].key, original);
    assert_eq!(scanner.streams[1].decoder.mixed_store_len(), 4);
    assert_eq!(scanner.streams[1].fragments.fragments_known, 0);
}
