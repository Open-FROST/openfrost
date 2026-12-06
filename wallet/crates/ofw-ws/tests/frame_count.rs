//! These tests check that one read takes at most `Limits::max_frames` frames, so a server that
//! sends only pings or empty fragments can't hold a read forever.

mod peer;

use ofw_ws::{Limits, Message, WsError};
use peer::{
    assert_closed_with, close_payload, failure, frame, frames, sent_frames, serving, serving_with,
    CLOSE, CONTINUATION, FIN, NORMAL, PING, POLICY_VIOLATION, PONG, TEXT,
};

/// This is the frame limit for most of these tests, small so that each test is fast.
const MAX_FRAMES: usize = 8;

/// This is far more frames than the limit, so a read that ignored the limit would end only at
/// the end of the stream.
const ENDLESS: usize = 2000;

/// A frame with no payload takes two bytes: its first byte and its length.
const EMPTY_FRAME_BYTES: u64 = 2;

/// This is the default frame limit.
const DEFAULT_MAX_FRAMES: usize = 1024;

/// These limits let a read take only a few frames.
fn few_frames() -> Limits {
    Limits {
        max_frames: MAX_FRAMES,
        ..Limits::default()
    }
}

/// This is a text message in `count` fragments, at least two, each holding one `a`.
fn fragmented(count: usize) -> Vec<u8> {
    let mut parts = vec![frame(TEXT, b"a")];
    parts.extend((2..count).map(|_| frame(CONTINUATION, b"a")));
    parts.push(frame(FIN | CONTINUATION, b"a"));
    frames(&parts)
}

/// This is the text message `abcd` in four fragments, with `pings` pings before the last one.
fn with_pings(pings: usize) -> Vec<u8> {
    frames(&[
        frame(TEXT, b"a"),
        frame(CONTINUATION, b"b"),
        frame(CONTINUATION, b"c"),
        frame(FIN | PING, b"").repeat(pings),
        frame(FIN | CONTINUATION, b"d"),
    ])
}

/// These are the first bytes of the frames the client sent.
fn sent_firsts(written: &[u8]) -> Vec<u8> {
    sent_frames(written)
        .iter()
        .map(|frame| frame.first)
        .collect()
}

#[test]
fn endless_pings_fail_after_the_frame_limit() {
    let mut socket = serving_with(frame(FIN | PING, b"").repeat(ENDLESS), few_frames());
    assert!(matches!(failure(&mut socket), WsError::TooManyFrames));
    let peer = socket.get_ref();
    assert_eq!(peer.read_position(), EMPTY_FRAME_BYTES * MAX_FRAMES as u64);
    // The client answered each ping it took, then failed the connection.
    let mut expected = vec![FIN | PONG; MAX_FRAMES];
    expected.push(FIN | CLOSE);
    assert_eq!(sent_firsts(&peer.written), expected);
    let close = &sent_frames(&peer.written)[MAX_FRAMES];
    assert_eq!(close.payload, POLICY_VIOLATION.to_be_bytes());
    assert!(matches!(socket.read(), Err(WsError::Closed)));
}

#[test]
fn endless_empty_continuations_fail_after_the_frame_limit() {
    let continuations = frame(CONTINUATION, b"").repeat(ENDLESS);
    let bytes = [frame(TEXT, b""), continuations].concat();
    let mut socket = serving_with(bytes, few_frames());
    assert!(matches!(failure(&mut socket), WsError::TooManyFrames));
    let read = socket.get_ref().read_position();
    assert_eq!(read, EMPTY_FRAME_BYTES * MAX_FRAMES as u64);
    assert_closed_with(&socket, POLICY_VIOLATION);
}

#[test]
fn a_message_in_as_many_fragments_as_the_limit_arrives() {
    let mut socket = serving_with(fragmented(MAX_FRAMES), few_frames());
    let whole = Message::Text("a".repeat(MAX_FRAMES));
    assert_eq!(socket.read().unwrap(), whole);
    let mut socket = serving_with(fragmented(MAX_FRAMES + 1), few_frames());
    assert!(matches!(failure(&mut socket), WsError::TooManyFrames));
    assert_closed_with(&socket, POLICY_VIOLATION);
}

#[test]
fn each_read_counts_its_own_frames() {
    let bytes = [fragmented(MAX_FRAMES), fragmented(MAX_FRAMES)].concat();
    let mut socket = serving_with(bytes, few_frames());
    for _ in 0..2 {
        let whole = Message::Text("a".repeat(MAX_FRAMES));
        assert_eq!(socket.read().unwrap(), whole);
    }
}

#[test]
fn pings_between_fragments_count_toward_the_limit() {
    // Four fragments and four pings make eight frames, which is the limit.
    let mut socket = serving_with(with_pings(4), few_frames());
    assert_eq!(socket.read().unwrap(), Message::Text("abcd".into()));
    assert_eq!(sent_firsts(&socket.get_ref().written), [FIN | PONG; 4]);
    // A fifth ping leaves the last fragment past the limit.
    let mut socket = serving_with(with_pings(5), few_frames());
    assert!(matches!(failure(&mut socket), WsError::TooManyFrames));
    let mut expected = vec![FIN | PONG; 5];
    expected.push(FIN | CLOSE);
    assert_eq!(sent_firsts(&socket.get_ref().written), expected);
}

#[test]
fn a_close_at_the_frame_limit_is_read() {
    let pings = frame(FIN | PING, b"").repeat(MAX_FRAMES - 1);
    let close = frame(FIN | CLOSE, &close_payload(NORMAL, ""));
    let mut socket = serving_with([pings, close].concat(), few_frames());
    assert_eq!(socket.read().unwrap(), Message::Close(Some(NORMAL)));
}

#[test]
fn the_default_limit_is_1024_frames() {
    assert_eq!(Limits::default().max_frames, DEFAULT_MAX_FRAMES);
    let pings = |count| frame(FIN | PING, b"").repeat(count);
    let hi = frame(FIN | TEXT, b"hi");
    let mut socket = serving([pings(DEFAULT_MAX_FRAMES - 1), hi.clone()].concat());
    assert_eq!(socket.read().unwrap(), Message::Text("hi".into()));
    let mut socket = serving([pings(DEFAULT_MAX_FRAMES), hi].concat());
    assert!(matches!(failure(&mut socket), WsError::TooManyFrames));
}
