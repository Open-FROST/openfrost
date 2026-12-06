//! These tests check that `wipe` overwrites every byte of a slice with zero. A safe test can't
//! see whether the compiler drops a store before a free, so `wipe` uses volatile writes.

#![forbid(unsafe_code)]

use ofw_os::wipe;

#[test]
fn wipe_zeroes_every_byte() {
    for len in [1, 2, 3, 7, 16, 31, 64, 1000] {
        let mut buf: Vec<u8> = (0..len).map(|i| ((i % 251) + 1) as u8).collect();
        assert!(buf.iter().all(|&byte| byte != 0));
        wipe(&mut buf);
        assert!(
            buf.iter().all(|&byte| byte == 0),
            "wipe left non-zero bytes in a {len}-byte slice"
        );
    }
}

#[test]
fn wipe_accepts_an_empty_slice() {
    let mut empty: [u8; 0] = [];
    wipe(&mut empty);
    assert!(empty.is_empty());
}

#[test]
fn wipe_zeroes_only_the_given_subslice() {
    let mut buf = [0xAAu8; 12];
    wipe(&mut buf[3..9]);
    assert_eq!(&buf[..3], &[0xAA; 3]);
    assert_eq!(&buf[3..9], &[0; 6]);
    assert_eq!(&buf[9..], &[0xAA; 3]);
}
