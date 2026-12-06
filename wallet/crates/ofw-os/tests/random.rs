//! These tests read the OS's randomness through `random_bytes`, which exists on macOS and Linux.

#![cfg(any(target_os = "macos", target_os = "linux"))]

use ofw_os::random_bytes;

/// This is longer than the 256 bytes `getentropy` fills per call, and isn't a multiple of 256.
const LENGTH: usize = 1000;

/// Each byte of this many fills is zero in every fill with a chance of 2^-64.
const FILLS: usize = 8;

/// 16 random bytes in a row are all zero with a chance of 2^-128.
const ZERO_RUN: usize = 16;

#[test]
fn no_call_leaves_a_chunk_unfilled() {
    // A chunk the call skips stays zero, which shows as a long run of zeros. A single skipped
    // byte hides among random zeros, so `every_position_gets_random_bytes` covers bytes.
    for _ in 0..FILLS {
        let mut buf = [0u8; LENGTH];
        random_bytes(&mut buf).expect("the OS gives random bytes");
        let run = buf
            .windows(ZERO_RUN)
            .position(|window| window == [0; ZERO_RUN]);
        assert_eq!(run, None, "the call left bytes unfilled");
    }
}

#[test]
fn every_position_gets_random_bytes() {
    // A byte the call skips stays zero in every fill, so the OR of all fills shows each skip.
    let mut seen = [0u8; LENGTH];
    for _ in 0..FILLS {
        let mut buf = [0u8; LENGTH];
        random_bytes(&mut buf).expect("the OS gives random bytes");
        for (seen, byte) in seen.iter_mut().zip(buf) {
            *seen |= byte;
        }
    }
    let skipped: Vec<usize> = (0..LENGTH).filter(|&at| seen[at] == 0).collect();
    assert!(
        skipped.is_empty(),
        "these bytes were never filled: {skipped:?}"
    );
}

#[test]
fn two_calls_differ() {
    let mut first = [0u8; LENGTH];
    let mut second = [0u8; LENGTH];
    random_bytes(&mut first).expect("the OS gives random bytes");
    random_bytes(&mut second).expect("the OS gives random bytes");
    assert_ne!(first, second);
}

#[test]
fn an_empty_buffer_needs_no_bytes() {
    assert!(random_bytes(&mut []).is_ok());
}
