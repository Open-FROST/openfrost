use super::*;
use crate::Worker;
use ofw_ws::{Limits, Message, WebSocket};
use std::{
    cell::Cell,
    io::{self, Read, Write},
};

struct Closing<'a> {
    bytes: &'static [u8],
    time: &'a Cell<Duration>,
}

impl Read for Closing<'_> {
    fn read(&mut self, dst: &mut [u8]) -> io::Result<usize> {
        let n = self.bytes.read(dst)?;
        if self.bytes.is_empty() {
            self.time.set(FRAME_LIMIT);
        }
        Ok(n)
    }
}

impl Write for Closing<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn closing_read(bytes: &'static [u8], expected: Error) {
    let mut worker = Worker::spawn(move |control, _| {
        let time = Cell::new(Duration::ZERO);
        let clock = || time.get();
        let timers = Timers::new(&clock, &control);
        timers.pending_count(FRAME_LIMIT / 2);
        let wire = Closing { bytes, time: &time };
        let mut socket = WebSocket::from_upgraded(wire, Limits::default());
        let error = match socket.read_step() {
            Ok(Some(Message::Close(_))) => Error::Closed,
            Err(error) => Error::from(error),
            _ => panic!("expected a terminal read"),
        };
        assert_eq!(error, expected);
        timers.finish_step(Err(error), |_, _| panic!("failed socket"))
    })
    .unwrap();
    assert!(matches!(worker.recv_timeout(FRAME_LIMIT),
        Ok(Some(Update::Expired(Timeout::Count(id)))) if id == "soon"));
    assert_eq!(worker.recv_timeout(FRAME_LIMIT).err(), Some(expected));
}

#[test]
fn count_expires_during_tls_close_notify() {
    // SecureTransport returns a successful zero-byte plaintext read.
    closing_read(&[], Error::Io(io::ErrorKind::UnexpectedEof));
}

#[test]
fn count_expires_during_websocket_close() {
    closing_read(&[0x88, 0], Error::Closed);
}

#[test]
fn retiring_due_requests_preserves_entropy_errors() {
    let mut worker = Worker::spawn(|control, _| {
        let timers = Timers::new(&|| FRAME_LIMIT, &control);
        timers.pending_count(FRAME_LIMIT);
        timers.finish_step(Err(Error::Entropy), |_, _| panic!("failed socket"))
    })
    .unwrap();
    assert!(matches!(worker.recv_timeout(FRAME_LIMIT),
        Ok(Some(Update::Expired(Timeout::Count(id)))) if id == "soon"));
    assert_eq!(worker.recv_timeout(FRAME_LIMIT).err(), Some(Error::Entropy));
}
