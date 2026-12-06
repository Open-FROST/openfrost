//! This crate is the wallet's WebSocket client (RFC 6455), over any stream.
//!
//! [`connect`] sends the opening handshake over a stream the caller has opened, such as a
//! `TcpStream` or a TLS stream, and checks the server's answer. The [`WebSocket`] it gives sends
//! text and binary messages, reads messages, answers pings and closes the connection.
//!
//! Everything the server sends is untrusted. [`Limits`] caps each frame before a byte of its
//! payload is read, and caps each message as its fragments arrive. It also caps the frames one
//! read takes, so a server that sends only pings or empty fragments can't hold a read forever.
//! Any break of RFC 6455 fails the connection with its own [`WsError`]. The client offers no
//! extension or subprotocol and accepts none. SHA-1 for the handshake comes from RustCrypto's
//! `sha1` crate, under the wallet's exception for widely used crypto libraries (decisions 25 and
//! 27 in `doc/decisions.md`).
//!
//! The client keeps no clock, so the caller owns every deadline. The stream must block, and the
//! caller sets its read and write timeouts. A timeout error from the stream ends the call with
//! [`WsError::Io`] and fails the connection. Without a timeout, a server that stops sending, or
//! sends one byte a minute, holds [`connect`] or [`WebSocket::read`] for as long as it likes. A
//! stream's timeout bounds each read from the stream, not a whole call. A caller that needs a
//! deadline for a whole call gives a stream that fails every read once the deadline passes.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod error;
mod frame;
mod handshake;
mod socket;

pub use error::WsError;
pub use handshake::{accept_key, connect};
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
