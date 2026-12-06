//! This module stands in for a WebSocket server, over an in-memory stream. It also builds the
//! frames a server sends and reads the frames the client sent.

// Each test file uses a different part of this module.
#![allow(dead_code)]

use std::io::{self, Cursor, Read, Write};

use ofw_ws::{Limits, WebSocket, WsError};

pub const FIN: u8 = 0x80;
pub const CONTINUATION: u8 = 0x0;
pub const TEXT: u8 = 0x1;
pub const BINARY: u8 = 0x2;
pub const CLOSE: u8 = 0x8;
pub const PING: u8 = 0x9;
pub const PONG: u8 = 0xa;

/// RFC 6455 section 7.4.1 gives these close codes.
pub const NORMAL: u16 = 1000;
pub const PROTOCOL_ERROR: u16 = 1002;
pub const NO_STATUS: u16 = 1005;
pub const INVALID_DATA: u16 = 1007;
pub const POLICY_VIOLATION: u16 = 1008;
pub const TOO_BIG: u16 = 1009;

/// The answer to a request, built once the client has written the request.
type Answer = Box<dyn FnOnce(&str) -> Vec<u8>>;

/// `Peer` serves bytes to the client and records every byte the client writes.
pub struct Peer {
    incoming: Cursor<Vec<u8>>,
    answer: Option<Answer>,
    pub written: Vec<u8>,
}

impl Peer {
    /// This peer serves `bytes`, then ends the stream.
    pub fn serving(bytes: Vec<u8>) -> Self {
        Self {
            incoming: Cursor::new(bytes),
            answer: None,
            written: Vec::new(),
        }
    }

    /// This peer reads the client's request at the client's first read, and serves the bytes
    /// `answer` gives for the request.
    pub fn answering(answer: impl FnOnce(&str) -> Vec<u8> + 'static) -> Self {
        Self {
            answer: Some(Box::new(answer)),
            ..Self::serving(Vec::new())
        }
    }

    /// This is how many bytes the client has read so far.
    pub fn read_position(&self) -> u64 {
        self.incoming.position()
    }
}

impl Read for Peer {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if let Some(answer) = self.answer.take() {
            let request = String::from_utf8(self.written.clone()).expect("the request is text");
            self.incoming = Cursor::new(answer(&request));
        }
        self.incoming.read(buf)
    }
}

impl Write for Peer {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.written.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// This is a connection whose server sends `bytes`, with the default limits.
pub fn serving(bytes: Vec<u8>) -> WebSocket<Peer> {
    serving_with(bytes, Limits::default())
}

/// This is a connection whose server sends `bytes`, with `limits`.
pub fn serving_with(bytes: Vec<u8>, limits: Limits) -> WebSocket<Peer> {
    WebSocket::from_upgraded(Peer::serving(bytes), limits)
}

/// This reads one message, which must fail, and returns the error.
pub fn failure(socket: &mut WebSocket<Peer>) -> WsError {
    socket.read().expect_err("the server broke RFC 6455")
}

/// This checks that the client sent exactly one frame, a masked close frame with `code`.
pub fn assert_closed_with(socket: &WebSocket<Peer>, code: u16) {
    let sent = sent_frames(&socket.get_ref().written);
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0].first, FIN | CLOSE);
    assert!(sent[0].mask.is_some(), "a client frame must be masked");
    assert_eq!(sent[0].payload, code.to_be_bytes());
}

pub fn frames(parts: &[Vec<u8>]) -> Vec<u8> {
    parts.concat()
}

pub fn close_payload(code: u16, reason: &str) -> Vec<u8> {
    [&code.to_be_bytes()[..], reason.as_bytes()].concat()
}

/// This is an unmasked server frame with `first` as its first byte, and the shortest length.
pub fn frame(first: u8, payload: &[u8]) -> Vec<u8> {
    let mut frame = vec![first];
    match payload.len() {
        len @ 0..=125 => frame.push(len as u8),
        len @ 126..=0xffff => {
            frame.push(126);
            frame.extend((len as u16).to_be_bytes());
        }
        len => {
            frame.push(127);
            frame.extend((len as u64).to_be_bytes());
        }
    }
    frame.extend_from_slice(payload);
    frame
}

/// This is one frame the client sent, unmasked.
#[derive(Debug)]
pub struct Sent {
    pub first: u8,
    /// This is the 7-bit length field, which is 126 or 127 when a longer length follows.
    pub short_length: u8,
    pub mask: Option<[u8; 4]>,
    pub payload: Vec<u8>,
}

/// This reads every frame in `bytes`, following RFC 6455 section 5.2.
pub fn sent_frames(mut bytes: &[u8]) -> Vec<Sent> {
    let mut frames = Vec::new();
    while !bytes.is_empty() {
        let (frame, rest) = sent_frame(bytes);
        frames.push(frame);
        bytes = rest;
    }
    frames
}

/// This reads the first frame in `bytes`, and gives the bytes after the frame.
fn sent_frame(bytes: &[u8]) -> (Sent, &[u8]) {
    let (first, masked, short_length) = (bytes[0], bytes[1] & 0x80 != 0, bytes[1] & 0x7f);
    let (len, rest) = match short_length {
        126 => (
            usize::from(u16::from_be_bytes([bytes[2], bytes[3]])),
            &bytes[4..],
        ),
        127 => {
            let len = u64::from_be_bytes(bytes[2..10].try_into().unwrap());
            (len as usize, &bytes[10..])
        }
        len => (usize::from(len), &bytes[2..]),
    };
    let (mask, rest) = match masked {
        true => (Some(rest[..4].try_into().unwrap()), &rest[4..]),
        false => (None, rest),
    };
    let key = mask.unwrap_or([0; 4]).into_iter().cycle();
    let payload = rest[..len].iter().zip(key).map(|(byte, key)| byte ^ key);
    let (payload, rest) = (payload.collect(), &rest[len..]);
    (
        Sent {
            first,
            short_length,
            mask,
            payload,
        },
        rest,
    )
}
