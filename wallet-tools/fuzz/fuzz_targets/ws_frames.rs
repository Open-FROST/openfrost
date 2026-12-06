//! This fuzz target feeds arbitrary bytes as server frames after a valid handshake through
//! `ofw_ws::WebSocket` with default limits, reads messages until an error and checks that reading
//! never panics, stops reading once its input ends and keeps every message within the limits.

#![no_main]
#![forbid(unsafe_code)]

use std::io::{self, Read, Write};

use libfuzzer_sys::fuzz_target;
use ofw_ws::{Limits, Message, WebSocket, WsError};

/// This in-memory stream serves a fixed slice of server frame bytes and discards every frame the
/// client writes back.
struct FrameStream<'a> {
    data: &'a [u8],
    read_pos: usize,
    eof_reads: usize,
}

impl<'a> FrameStream<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            read_pos: 0,
            eof_reads: 0,
        }
    }
}

impl Read for FrameStream<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        assert!(self.read_pos <= self.data.len());
        let remaining = &self.data[self.read_pos..];
        if remaining.is_empty() {
            self.eof_reads += 1;
            assert!(
                self.eof_reads <= 1,
                "ofw-ws kept reading after the stream reached EOF"
            );
            return Ok(0);
        }
        let count = buf.len().min(remaining.len());
        buf[..count].copy_from_slice(&remaining[..count]);
        self.read_pos += count;
        Ok(count)
    }
}

impl Write for FrameStream<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fuzz_target!(|data: &[u8]| {
    let limits = Limits::default();
    let mut socket = WebSocket::from_upgraded(FrameStream::new(data), limits);
    let mut saw_close = false;
    let mut total_payload = 0usize;

    loop {
        match socket.read() {
            Ok(Message::Text(text)) => {
                assert!(!saw_close, "ofw-ws returned a text message after Close");
                assert!(text.len() <= limits.max_message);
                total_payload += text.len();
                assert!(total_payload <= data.len());
            }
            Ok(Message::Binary(bytes)) => {
                assert!(!saw_close, "ofw-ws returned a binary message after Close");
                assert!(bytes.len() <= limits.max_message);
                total_payload += bytes.len();
                assert!(total_payload <= data.len());
            }
            Ok(Message::Close(code)) => {
                assert!(!saw_close, "ofw-ws returned Close twice");
                if let Some(code) = code {
                    assert!(matches!(code, 1000..=1003 | 1007..=1014 | 3000..=4999));
                }
                saw_close = true;
            }
            Err(WsError::Closed) => {
                assert!(saw_close, "ofw-ws returned Closed before Close or an error");
                break;
            }
            Err(
                WsError::MaskedFromServer
                | WsError::ReservedBits
                | WsError::ReservedOpcode
                | WsError::BadLength
                | WsError::BadFragment
                | WsError::ControlTooLong
                | WsError::TooLarge
                | WsError::TooManyFrames
                | WsError::InvalidUtf8
                | WsError::BadClose
                | WsError::UnexpectedEof,
            ) => {
                assert!(!saw_close, "ofw-ws returned a frame error after Close");
                break;
            }
            Err(WsError::Handshake(_) | WsError::BadAccept) => {
                panic!("WebSocket::read returned a handshake error after upgrade");
            }
            // The stream never fails, but an automatic pong takes its mask from the OS's
            // randomness, and a failure there is a valid end of the read.
            Err(WsError::Io(_)) => break,
        }
    }

    assert!(socket.get_ref().eof_reads <= 1);
    assert!(matches!(socket.read(), Err(WsError::Closed)));
});
