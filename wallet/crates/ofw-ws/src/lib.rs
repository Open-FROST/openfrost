//! This crate is the wallet's WebSocket client (RFC 6455), over any stream.
//!
//! [`connect`] sends the opening handshake over a stream the caller has opened, such as a
//! `TcpStream` or a TLS stream, and checks the server's answer. The [`WebSocket`] it gives sends
//! text and binary messages, reads messages, answers pings and closes the connection.
//!
//! [`connect`] uses the operating system for the handshake key and each frame mask.
//! [`connect_with_random`] accepts a fallible source for both. A failed draw ends the
//! connection with [`WsError::Entropy`], even while answering a close or a protocol error.
//!
//! Everything the server sends is untrusted. [`Limits`] caps each frame before a byte of its
//! payload is read, and caps each message as its fragments arrive. It also caps the frames one
//! read takes, so a server that sends only pings or empty fragments can't hold a read forever.
//! Any break of RFC 6455 fails the connection with its own [`WsError`]. The client offers no
//! extension or subprotocol and accepts none. SHA-1 for the handshake comes from RustCrypto's
//! `sha1` crate, under the wallet's exception for widely used crypto libraries (decisions 25 and
//! 27 in `doc/decisions.md`).
//!
//! The client keeps no clock, so the caller owns every deadline. The stream must block, and one
//! deadline must bound its reads, writes and flushes. [`connect`] writes its request, and
//! [`WebSocket::read`] writes pongs and close frames, so a stream that bounds only its reads
//! leaves a write blocked for as long as the server doesn't read. A stream's timeout bounds each
//! read or write, not a whole call, so a server that sends one byte a minute still holds a call
//! for as long as it likes.
//!
//! A caller that needs a deadline for a whole call gives a stream that bounds each read, write
//! and flush by the time left until one absolute deadline, and fails once the deadline passes.
//! Over a socket, the stream can set the socket's read and write timeouts to the time left before
//! each call, or cancel a blocked call in some other way. A check of the deadline before each
//! call isn't enough. A ping can arrive just before the deadline, and the write of its pong can
//! then block long past the deadline, for as long as the server doesn't read.
//!
//! A timeout from the stream usually ends the call with [`WsError::Io`] and fails the
//! connection. Two writes are the exception, because the call already has its result. When the
//! client answers the server's close frame, a failed write is ignored, and `read` gives the
//! close. When the client sends a close frame for a protocol error, a failed write is ignored,
//! and `read` gives the protocol error.
//!
//! [`WebSocket::read_step`] lets the caller service outgoing work after each leading
//! ping or pong. It shares the frame budget with subsequent reads. It keeps the same
//! deadline rules. A timeout before its first byte returns `Ok(None)` and permits reuse.
//! A timeout after any byte, between fragments or during a pong fails the connection.
//! The two close writes above still leave the socket closed. Callers using a buffered
//! transport must also enforce a deadline on any partial transport record.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod error;
mod frame;
mod handshake;
mod socket;

pub use error::WsError;
pub use handshake::{accept_key, connect, connect_with_random};
pub use socket::WebSocket;

/// A frame's payload holds at most 1 MiB by default.
const DEFAULT_MAX_FRAME: usize = 1024 * 1024;
/// A message holds at most 4 MiB by default.
const DEFAULT_MAX_MESSAGE: usize = 4 * 1024 * 1024;
/// One read takes at most 1024 frames by default.
const DEFAULT_MAX_FRAMES: usize = 1024;

/// This caps what the client takes from a server.
///
/// The client reads a payload only as its bytes arrive. It never grows a frame's buffer past
/// `max_frame` or a message's buffer past `max_message`, and it holds one of each at a time. One
/// read takes at most `max_frames` frames, so it also sends at most that many pongs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// This is the longest frame payload, in bytes. The default is 1 MiB.
    pub max_frame: usize,
    /// This is the longest message, in bytes, across all its fragments. The default is 4 MiB.
    pub max_message: usize,
    /// This is the most frames one [`WebSocket::read`] takes, control frames included. A read
    /// that takes this many frames and has neither a whole message nor a close fails with
    /// [`WsError::TooManyFrames`]. The default is 1024.
    pub max_frames: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_frame: DEFAULT_MAX_FRAME,
            max_message: DEFAULT_MAX_MESSAGE,
            max_frames: DEFAULT_MAX_FRAMES,
        }
    }
}

/// This is one message from the server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Message {
    /// This is a text message.
    Text(String),
    /// This is a binary message.
    Binary(Vec<u8>),
    /// The server closed the connection. This holds the status code from the server's close
    /// frame, or `None` when the frame held no code.
    Close(Option<u16>),
}
