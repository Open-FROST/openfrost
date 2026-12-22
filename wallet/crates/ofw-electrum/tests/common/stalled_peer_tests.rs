//! These tests control the order of cancellation and reads without a socket race.

#![forbid(unsafe_code)]

use std::io::{self, Read};
use std::sync::mpsc;

use super::common::pin_store::{read_stalled_peer, StalledPeerOutcome};

const UNEXPECTED_BYTE: u8 = b'{';

#[derive(Default)]
struct LateByte {
    reads: usize,
}

impl Read for LateByte {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        self.reads += 1;
        match self.reads {
            1 => Err(io::ErrorKind::WouldBlock.into()),
            2 => {
                buf[0] = UNEXPECTED_BYTE;
                Ok(1)
            }
            _ => Ok(0),
        }
    }
}

#[test]
fn disconnected_sender_does_not_hide_a_late_byte() {
    let (done_tx, done_rx) = mpsc::channel();
    drop(done_tx);
    let mut reader = LateByte::default();
    let outcome = read_stalled_peer(&mut reader, &done_rx, false, false);
    assert_eq!(outcome, StalledPeerOutcome::UnexpectedByte(UNEXPECTED_BYTE));
    assert_eq!(reader.reads, 2);
}
