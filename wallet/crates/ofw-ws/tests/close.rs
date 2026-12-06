//! These tests check the closing handshake and how a failed connection stays closed, against
//! RFC 6455 sections 5.5 and 7.

mod peer;

use std::io::{self, Cursor, Read, Write};

use ofw_ws::{Limits, Message, WebSocket, WsError};
use peer::{
    assert_closed_with, close_payload, failure, frame, frames, sent_frames, serving, CLOSE, FIN,
    INVALID_DATA, NORMAL, NO_STATUS, PING, PONG, PROTOCOL_ERROR, TEXT,
};

/// `Broken` is a stream that ends at once and fails every write.
struct Broken;

impl Read for Broken {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        Ok(0)
    }
}

impl Write for Broken {
    fn write(&mut self, _: &[u8]) -> io::Result<usize> {
        Err(io::ErrorKind::BrokenPipe.into())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// `TimedOut` serves its bytes, and fails every write as a stream whose write timeout passed.
struct TimedOut(Cursor<Vec<u8>>);

impl Read for TimedOut {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.read(buf)
    }
}

impl Write for TimedOut {
    fn write(&mut self, _: &[u8]) -> io::Result<usize> {
        Err(io::ErrorKind::TimedOut.into())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn timed_out(bytes: Vec<u8>) -> WebSocket<TimedOut> {
    WebSocket::from_upgraded(TimedOut(Cursor::new(bytes)), Limits::default())
}

#[test]
fn a_failed_answer_to_a_close_still_gives_the_close() {
    let mut socket = timed_out(frame(FIN | CLOSE, &close_payload(NORMAL, "")));
    assert_eq!(socket.read().unwrap(), Message::Close(Some(NORMAL)));
    assert!(matches!(socket.read(), Err(WsError::Closed)));
}

#[test]
fn a_failed_close_after_a_protocol_error_keeps_the_error() {
    let mut socket = timed_out(frame(FIN | 3, b""));
    assert!(matches!(socket.read(), Err(WsError::ReservedOpcode)));
    assert!(matches!(socket.read(), Err(WsError::Closed)));
}

#[test]
fn a_failed_pong_gives_the_write_error() {
    let mut socket = timed_out(frame(FIN | PING, b""));
    let error = socket.read().expect_err("the pong can't be sent");
    assert!(matches!(error, WsError::Io(error) if error.kind() == io::ErrorKind::TimedOut));
    assert!(matches!(socket.read(), Err(WsError::Closed)));
}

#[test]
fn a_server_close_is_answered_and_ends_the_connection() {
    let mut socket = serving(frame(FIN | CLOSE, &close_payload(NORMAL, "bye")));
    assert_eq!(socket.read().unwrap(), Message::Close(Some(NORMAL)));
    assert_closed_with(&socket, NORMAL);
    assert!(matches!(socket.read(), Err(WsError::Closed)));
    assert!(matches!(socket.send_text("late"), Err(WsError::Closed)));
    assert!(matches!(socket.close(NORMAL), Err(WsError::Closed)));
}

#[test]
fn an_empty_close_has_no_code() {
    let mut socket = serving(frame(FIN | CLOSE, b""));
    assert_eq!(socket.read().unwrap(), Message::Close(None));
    let sent = sent_frames(&socket.get_ref().written);
    assert_eq!((sent.len(), sent[0].first), (1, FIN | CLOSE));
    assert!(sent[0].payload.is_empty());
}

#[test]
fn a_bad_close_frame_fails() {
    for payload in [
        vec![3],
        close_payload(NO_STATUS, ""),
        close_payload(999, ""),
    ] {
        let mut socket = serving(frame(FIN | CLOSE, &payload));
        assert!(matches!(failure(&mut socket), WsError::BadClose));
        assert_closed_with(&socket, PROTOCOL_ERROR);
    }
    let mut socket = serving(frame(FIN | CLOSE, &[0x03, 0xe8, 0xc3, 0x28]));
    assert!(matches!(failure(&mut socket), WsError::InvalidUtf8));
    assert_closed_with(&socket, INVALID_DATA);
}

#[test]
fn after_close_the_client_still_reads_and_answers_pings() {
    let mut socket = serving(frames(&[
        frame(FIN | TEXT, b"in flight"),
        frame(FIN | PING, b"still here"),
        frame(FIN | CLOSE, &close_payload(NORMAL, "")),
    ]));
    socket.close(NORMAL).unwrap();
    socket.close(NORMAL).unwrap();
    assert!(matches!(socket.send_text("late"), Err(WsError::Closed)));
    assert_eq!(socket.read().unwrap(), Message::Text("in flight".into()));
    assert_eq!(socket.read().unwrap(), Message::Close(Some(NORMAL)));
    // RFC 6455 section 5.5.2 asks for a pong until the server's close arrives.
    let sent = sent_frames(&socket.get_ref().written);
    assert!(sent.iter().all(|frame| frame.mask.is_some()));
    let sent: Vec<(u8, &[u8])> = sent.iter().map(|f| (f.first, &f.payload[..])).collect();
    let close = NORMAL.to_be_bytes();
    assert_eq!(
        sent,
        [(FIN | CLOSE, &close[..]), (FIN | PONG, b"still here")]
    );
}

#[test]
fn close_refuses_a_code_that_must_not_be_sent() {
    let mut socket = serving(vec![]);
    assert!(matches!(socket.close(NO_STATUS), Err(WsError::BadClose)));
    assert!(socket.get_ref().written.is_empty());
}

#[test]
fn a_failed_connection_stays_closed() {
    let mut socket = serving(frames(&[frame(FIN | 3, b""), frame(FIN | TEXT, b"hi")]));
    assert!(matches!(failure(&mut socket), WsError::ReservedOpcode));
    assert!(matches!(socket.read(), Err(WsError::Closed)));
    assert!(matches!(socket.send_binary(b"x"), Err(WsError::Closed)));
    assert!(matches!(socket.close(NORMAL), Err(WsError::Closed)));
    assert!(matches!(socket.close(NO_STATUS), Err(WsError::Closed)));
}

#[test]
fn a_failed_write_closes_the_connection() {
    let mut socket = WebSocket::from_upgraded(Broken, Limits::default());
    assert!(matches!(socket.send_text("hi"), Err(WsError::Io(_))));
    assert!(matches!(socket.read(), Err(WsError::Closed)));
    assert!(matches!(socket.close(NORMAL), Err(WsError::Closed)));
}
