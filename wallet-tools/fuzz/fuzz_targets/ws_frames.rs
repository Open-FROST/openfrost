//! This fuzz target feeds arbitrary bytes as server frames after a valid handshake through
//! `ofw_ws::WebSocket`, once with the default limits and once with limits that the first five
//! input bytes choose. The chosen limits are small enough for the fuzzer to reach: one byte for
//! `max_frames`, then two little-endian bytes each for `max_frame` and `max_message`. The default
//! limits reach what the small ones can't: a frame with a 64-bit length, a payload read in more
//! than one step, and the default cap of 1024 frames in one read. Each run reads messages until
//! an error. It checks that reading never panics, stops reading once its input ends, keeps every
//! message within the limits, and never takes more than `max_frames` frames in one read.

#![no_main]
#![forbid(unsafe_code)]

use std::io::{self, Read, Write};

use libfuzzer_sys::fuzz_target;
use ofw_ws::{Limits, Message, WebSocket, WsError};

/// The first input bytes choose the limits for the second run.
const LIMIT_BYTES: usize = 5;
/// This bit of a frame's second byte marks a masked payload.
const MASKED: u8 = 0x80;
/// These bits of a frame's second byte hold the 7-bit length.
const SHORT_LENGTH: u8 = 0x7f;
/// These 7-bit lengths say that a 16-bit or a 64-bit length follows.
const LENGTH_16: u8 = 126;
const LENGTH_64: u8 = 127;
/// A masked frame's header carries a four-byte key.
const MASK_KEY_BYTES: usize = 4;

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

/// `limits` reads the limits from the first input bytes.
fn limits(bytes: &[u8; LIMIT_BYTES]) -> Limits {
    let [frames, frame_low, frame_high, message_low, message_high] = *bytes;
    Limits {
        max_frames: usize::from(frames),
        max_frame: usize::from(u16::from_le_bytes([frame_low, frame_high])),
        max_message: usize::from(u16::from_le_bytes([message_low, message_high])),
    }
}

/// `frame_starts` gives the offset of each frame in `data`, as RFC 6455 section 5.2 lays frames
/// out. A frame that ofw-ws accepts takes exactly these bytes, and the first frame it refuses
/// still starts where this says.
fn frame_starts(data: &[u8]) -> Vec<usize> {
    let mut starts = Vec::new();
    let mut at = 0;
    while at < data.len() {
        starts.push(at);
        match frame_len(&data[at..]) {
            Some(len) => at = at.saturating_add(len),
            None => break,
        }
    }
    starts
}

/// `frame_len` gives the length of the frame at the start of `bytes`, header included, or `None`
/// when the header runs past the end.
fn frame_len(bytes: &[u8]) -> Option<usize> {
    let second = *bytes.get(1)?;
    let (payload, header) = match second & SHORT_LENGTH {
        LENGTH_16 => (
            u64::from(u16::from_be_bytes(bytes.get(2..4)?.try_into().ok()?)),
            4,
        ),
        LENGTH_64 => (u64::from_be_bytes(bytes.get(2..10)?.try_into().ok()?), 10),
        short => (u64::from(short), 2),
    };
    let key = if second & MASKED != 0 {
        MASK_KEY_BYTES
    } else {
        0
    };
    usize::try_from(payload).ok()?.checked_add(header + key)
}

/// `frames_between` counts the frames that start in `from..to`, which a read that moved the
/// stream from `from` to `to` took.
fn frames_between(starts: &[usize], from: usize, to: usize) -> usize {
    starts.partition_point(|&start| start < to) - starts.partition_point(|&start| start < from)
}

/// This is what the target has seen of the connection so far.
#[derive(Default)]
struct Seen {
    close: bool,
    payload: usize,
}

impl Seen {
    /// `take` checks one result of `read`, and says whether to read again.
    fn take(&mut self, result: Result<Message, WsError>, limits: Limits, input: usize) -> bool {
        match result {
            Ok(Message::Text(text)) => self.message(text.len(), limits, input),
            Ok(Message::Binary(bytes)) => self.message(bytes.len(), limits, input),
            Ok(Message::Close(code)) => {
                assert!(!self.close, "ofw-ws returned Close twice");
                if let Some(code) = code {
                    assert!(matches!(code, 1000..=1003 | 1007..=1014 | 3000..=4999));
                }
                self.close = true;
            }
            Err(WsError::Closed) => {
                assert!(
                    self.close,
                    "ofw-ws returned Closed before Close or an error"
                );
                return false;
            }
            Err(error) => {
                check_error(&error, self.close);
                return false;
            }
        }
        true
    }

    /// `message` checks a text or binary message of `len` bytes.
    fn message(&mut self, len: usize, limits: Limits, input: usize) {
        assert!(!self.close, "ofw-ws returned a message after Close");
        assert!(len <= limits.max_message);
        self.payload += len;
        assert!(self.payload <= input);
    }
}

/// `check_error` checks an error that ends the connection.
fn check_error(error: &WsError, saw_close: bool) {
    match error {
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
        | WsError::UnexpectedEof => {
            assert!(!saw_close, "ofw-ws returned a frame error after Close");
        }
        WsError::Handshake(_) | WsError::BadAccept | WsError::Closed => {
            panic!("WebSocket::read returned {error:?} for a frame");
        }
        // The stream never fails, but an automatic pong takes its mask from the OS's randomness,
        // and a failure there is a valid end of the read.
        WsError::Io(_) => {}
    }
}

/// `run` reads messages from `data` until an error, and checks each read.
fn run(limits: Limits, data: &[u8]) {
    let starts = frame_starts(data);
    let mut socket = WebSocket::from_upgraded(FrameStream::new(data), limits);
    let mut seen = Seen::default();
    loop {
        let before = socket.get_ref().read_pos;
        let result = socket.read();
        let taken = frames_between(&starts, before, socket.get_ref().read_pos);
        let most = limits.max_frames;
        assert!(
            taken <= most,
            "one read took {taken} frames, over the limit of {most}"
        );
        if !seen.take(result, limits, data.len()) {
            break;
        }
    }
    assert!(socket.get_ref().eof_reads <= 1);
    assert!(matches!(socket.read(), Err(WsError::Closed)));
}

fuzz_target!(|data: &[u8]| {
    if let Some((limit_bytes, frames)) = data.split_first_chunk::<LIMIT_BYTES>() {
        run(Limits::default(), frames);
        run(limits(limit_bytes), frames);
    }
});
