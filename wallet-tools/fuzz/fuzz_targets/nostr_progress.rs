//! Compare incremental TLS record tracking with offsets in the complete input.
#![no_main]
#![forbid(unsafe_code)]

use libfuzzer_sys::fuzz_target;
use ofw_nostr_net::ReadProgress;
use std::time::Instant;

const HEADER: usize = 5;
const LENGTH: usize = 3;

fn check(data: &[u8], poll: usize, read: usize, plaintext: bool) {
    let mut progress = ReadProgress::default();
    let idle = Instant::now();
    let mut end = 0;
    let mut boundary = 0;
    for bytes in data.chunks(poll) {
        progress.begin_poll(idle);
        assert_eq!(progress.idle_deadline().is_some(), end == boundary);
        for chunk in bytes.chunks(read) {
            progress.ciphertext(chunk);
            assert_eq!(progress.idle_deadline(), None);
        }
        if plaintext {
            progress.plaintext();
        }
        assert_eq!(progress.finish_poll().ok(), plaintext.then_some(false));

        end += bytes.len();
        while boundary + HEADER <= end {
            let len = &data[boundary + LENGTH..boundary + HEADER];
            boundary += HEADER + usize::from(u16::from_be_bytes([len[0], len[1]]));
        }
        // A quiet poll can wait only at an exact record boundary.
        progress.begin_poll(idle);
        progress.ciphertext(&[]);
        let aligned = end == boundary;
        assert_eq!(progress.idle_deadline().is_some(), aligned);
        assert_eq!(progress.finish_poll().ok(), aligned.then_some(true));
    }
}

fuzz_target!(|data: &[u8]| {
    let Some((&split, records)) = data.split_first() else {
        return;
    };
    let stride = usize::from(split) + 1;
    let whole = records.len().max(1);
    check(records, 1, 1, true);
    check(records, stride, 1, false);
    check(records, whole, stride, true);
    check(records, whole, whole, false);
});
