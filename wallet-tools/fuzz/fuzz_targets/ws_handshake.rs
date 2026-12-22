//! This fuzz target feeds arbitrary bytes as the server's reply to `ofw_ws::connect`. The stream
//! puts the accept for the client's key in place of every `@ACCEPT@` in the input, so the fuzzer
//! can pass the accept check. After a handshake that succeeds, the target reads frames from the
//! rest of the input until an error or a close. It checks that a handshake succeeds only on a 101
//! status line with the right accept and no extension or subprotocol header, that `connect` never
//! reads past the blank line that ends the head, and that an error quotes at most one line of the
//! head.

#![no_main]
#![forbid(unsafe_code)]

use std::io::{self, Read, Write};

use libfuzzer_sys::fuzz_target;
use ofw_ws::{accept_key, connect, Limits, Message, WebSocket, WsError};

/// The stream puts the accept for the client's key in place of this marker.
const MARKER: &[u8] = b"@ACCEPT@";
/// The request's key line starts with this.
const KEY_LINE: &str = "Sec-WebSocket-Key: ";
/// `connect` reads at most this much of the head, as `MAX_HEAD` in `handshake.rs` says.
const MAX_HEAD: usize = 64 * 1024;
/// A blank line ends the head.
const END_OF_HEAD: &[u8] = b"\r\n\r\n";
/// A status line that switches protocols starts with this.
const SWITCHING: &[u8] = b"HTTP/1.1 101";
/// The client offers no extension and no subprotocol, so a head that names either must fail.
const UNOFFERED: [&[u8]; 2] = [b"sec-websocket-extensions", b"sec-websocket-protocol"];
/// Debug formatting writes one byte of the head as at most this many bytes, as `\u{1f}` does.
const MAX_ESCAPED_BYTE: usize = 6;
/// An error's own words, around the server text it quotes, take at most this many bytes.
const MAX_OWN_TEXT: usize = 128;
const HOST: &str = "relay.example.com";
const PATH: &str = "/";

/// This in-memory stream records every byte the client writes. At the client's first read, it
/// builds the server's reply from the fuzz input and the key in the client's request.
struct HandshakeStream<'a> {
    input: &'a [u8],
    reply: Option<Vec<u8>>,
    read_pos: usize,
    eof_reads: usize,
    written: Vec<u8>,
}

impl<'a> HandshakeStream<'a> {
    fn new(input: &'a [u8]) -> Self {
        Self {
            input,
            reply: None,
            read_pos: 0,
            eof_reads: 0,
            written: Vec::new(),
        }
    }
}

impl Read for HandshakeStream<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let reply = self
            .reply
            .get_or_insert_with(|| build_reply(self.input, &self.written));
        let remaining = &reply[self.read_pos..];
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

impl Write for HandshakeStream<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.written.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// `build_reply` is the fuzz input with the accept for the request's key in place of each
/// marker.
fn build_reply(input: &[u8], request: &[u8]) -> Vec<u8> {
    let accept = accept_key(request_key(request));
    let mut reply = Vec::with_capacity(input.len());
    let mut rest = input;
    while let Some(at) = find(rest, MARKER) {
        reply.extend_from_slice(&rest[..at]);
        reply.extend_from_slice(accept.as_bytes());
        rest = &rest[at + MARKER.len()..];
    }
    reply.extend_from_slice(rest);
    reply
}

/// `request_key` is the key the client sent in `request`.
fn request_key(request: &[u8]) -> &str {
    let request = std::str::from_utf8(request).expect("the request is ASCII");
    let key = request.lines().find_map(|line| line.strip_prefix(KEY_LINE));
    key.expect("the request sends a key")
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

/// `head_end` is where the head ends in `reply`, just past its blank line, if the head ends.
fn head_end(reply: &[u8]) -> Option<usize> {
    find(reply, END_OF_HEAD).map(|at| at + END_OF_HEAD.len())
}

/// `lines` splits `head` at each CRLF, as `connect` does.
fn lines(head: &[u8]) -> Vec<&[u8]> {
    let mut lines = Vec::new();
    let mut rest = head;
    while let Some(at) = find(rest, b"\r\n") {
        lines.push(&rest[..at]);
        rest = &rest[at + 2..];
    }
    lines.push(rest);
    lines
}

/// `header` splits a header line into its name and its value, trimmed of whitespace.
fn header(line: &[u8]) -> Option<(&[u8], &[u8])> {
    let colon = line.iter().position(|&byte| byte == b':')?;
    Some((&line[..colon], line[colon + 1..].trim_ascii()))
}

/// `is_accept` says whether `line` is a `Sec-WebSocket-Accept` header with `accept` as its value.
fn is_accept(line: &[u8], accept: &str) -> bool {
    header(line).is_some_and(|(name, value)| {
        name.eq_ignore_ascii_case(b"sec-websocket-accept") && value == accept.as_bytes()
    })
}

/// `is_unoffered` says whether `line` names an extension or a subprotocol, which the client
/// never offers.
fn is_unoffered(line: &[u8]) -> bool {
    header(line).is_some_and(|(name, _)| {
        UNOFFERED
            .iter()
            .any(|unoffered| name.eq_ignore_ascii_case(unoffered))
    })
}

/// `check_upgrade` checks a handshake that succeeded: the head ends where `connect` stopped
/// reading, and it switches protocols with the accept for the client's key.
fn check_upgrade(stream: &HandshakeStream) {
    let reply = stream.reply.as_deref().expect("connect read the reply");
    let end = head_end(reply).expect("an accepted head ends with a blank line");
    assert_eq!(stream.read_pos, end, "connect read past the blank line");
    assert!(end <= MAX_HEAD);
    let lines = lines(&reply[..end - END_OF_HEAD.len()]);
    let status = lines[0];
    let after = status.get(SWITCHING.len());
    assert!(status.starts_with(SWITCHING) && matches!(after, None | Some(b' ')));
    let accept = accept_key(request_key(&stream.written));
    assert!(lines[1..].iter().any(|line| is_accept(line, &accept)));
    let unoffered = lines[1..].iter().find(|line| is_unoffered(line));
    assert!(unoffered.is_none(), "connect accepted {unoffered:?}");
}

/// `check_failure` checks a handshake that failed: `connect` stopped at or before the end of the
/// head, and an error quotes at most one line of the head.
fn check_failure(stream: &HandshakeStream, error: &WsError) {
    let reply = stream.reply.as_deref().unwrap_or_default();
    let limit = head_end(reply).unwrap_or(reply.len()).min(MAX_HEAD);
    assert!(stream.read_pos <= limit, "connect read past the head");
    match error {
        WsError::Handshake(reason) => {
            let head = &reply[..stream.read_pos];
            let longest = lines(head).iter().map(|line| line.len()).max();
            let bound = MAX_OWN_TEXT + MAX_ESCAPED_BYTE * longest.unwrap_or(0);
            assert!(reason.len() <= bound, "the reason quotes more than a line");
        }
        // The key comes from the OS's randomness, and a failure there is a valid end.
        WsError::BadAccept | WsError::UnexpectedEof | WsError::Io(_) | WsError::Entropy => {}
        other => panic!("connect returned a frame error: {other:?}"),
    }
}

/// `read_frames` reads messages from the rest of the input until an error or a close, and checks
/// that each message stays within the limits.
fn read_frames(mut socket: WebSocket<&mut HandshakeStream>, limits: Limits) {
    loop {
        match socket.read() {
            Ok(Message::Text(text)) => assert!(text.len() <= limits.max_message),
            Ok(Message::Binary(bytes)) => assert!(bytes.len() <= limits.max_message),
            Ok(Message::Close(_)) => break,
            Err(WsError::Handshake(_) | WsError::BadAccept) => {
                panic!("WebSocket::read returned a handshake error after upgrade");
            }
            Err(WsError::Closed) => panic!("read returned Closed before a close or an error"),
            Err(_) => break,
        }
    }
    assert!(matches!(socket.read(), Err(WsError::Closed)));
}

fuzz_target!(|data: &[u8]| {
    let limits = Limits::default();
    let mut stream = HandshakeStream::new(data);
    match connect(&mut stream, HOST, PATH, limits) {
        Ok(socket) => {
            check_upgrade(socket.get_ref());
            read_frames(socket, limits);
        }
        Err(error) => check_failure(&stream, &error),
    }
    assert!(stream.eof_reads <= 1);
});
