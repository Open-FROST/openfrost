//! This module names every way a WebSocket connection fails.

use std::{error, fmt, io};

/// RFC 6455 section 7.4.1 gives these status codes for a client that fails the connection.
const PROTOCOL_ERROR: u16 = 1002;
const INVALID_DATA: u16 = 1007;
const POLICY_VIOLATION: u16 = 1008;
const TOO_BIG: u16 = 1009;

/// This is why the handshake or the connection failed.
///
/// Once a read or a send fails, the connection is closed, and later calls return
/// [`WsError::Closed`]. A code that `close` refuses leaves the connection open.
#[derive(Debug)]
pub enum WsError {
    /// The opening handshake failed, for the reason given. The reason may also be a host or path
    /// that a request can't carry.
    Handshake(String),
    /// The server's `Sec-WebSocket-Accept` is missing, or doesn't match the client's key.
    BadAccept,
    /// The server masked a frame, which only a client may do.
    MaskedFromServer,
    /// The server set a reserved bit, with no extension agreed.
    ReservedBits,
    /// The server sent a frame with a reserved opcode.
    ReservedOpcode,
    /// The server gave a frame's length in more bytes than the length needs.
    BadLength,
    /// The server sent a fragment with no message to continue, started a message inside another
    /// message, or fragmented a control frame.
    BadFragment,
    /// The server sent a control frame longer than 125 bytes.
    ControlTooLong,
    /// A frame or a message is over its limit in [`Limits`](crate::Limits).
    TooLarge,
    /// One read took [`Limits::max_frames`](crate::Limits::max_frames) frames and has neither a
    /// whole message nor a close, as when a server sends only pings or empty fragments.
    TooManyFrames,
    /// A text message or a close reason isn't valid UTF-8.
    InvalidUtf8,
    /// A close frame has a one-byte payload, or a status code that RFC 6455 doesn't let an
    /// endpoint send. `close` gives this error for such a code too.
    BadClose,
    /// The connection is closed, because a close frame went out or came in, or because of an
    /// earlier error.
    Closed,
    /// The random source failed to fill the handshake key or a frame mask.
    Entropy,
    /// Reading or writing the stream failed, or a buffer for the
    /// server's data couldn't be allocated.
    Io(io::Error),
    /// The stream ended in the middle of the handshake or a frame.
    UnexpectedEof,
}

impl WsError {
    /// `close_code` is the status code a client sends when this error fails the connection. An
    /// I/O error, a failed allocation or the end of the stream sends no close frame.
    pub(crate) fn close_code(&self) -> Option<u16> {
        match self {
            Self::TooLarge => Some(TOO_BIG),
            // No rule of RFC 6455 caps the frames in a message, so this limit is the client's
            // own policy.
            Self::TooManyFrames => Some(POLICY_VIOLATION),
            Self::InvalidUtf8 => Some(INVALID_DATA),
            Self::MaskedFromServer
            | Self::ReservedBits
            | Self::ReservedOpcode
            | Self::BadLength
            | Self::BadFragment
            | Self::ControlTooLong
            | Self::BadClose => Some(PROTOCOL_ERROR),
            Self::Handshake(_)
            | Self::BadAccept
            | Self::Closed
            | Self::Entropy
            | Self::Io(_)
            | Self::UnexpectedEof => None,
        }
    }
}

impl fmt::Display for WsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Handshake(reason) => {
                write!(f, "the WebSocket handshake failed, because {reason}")
            }
            Self::BadAccept => f.write_str("the server's Sec-WebSocket-Accept is missing or wrong"),
            Self::MaskedFromServer => f.write_str("the server sent a masked frame"),
            Self::ReservedBits => f.write_str("the server set a reserved bit in a frame"),
            Self::ReservedOpcode => f.write_str("the server sent a frame with a reserved opcode"),
            Self::BadLength => f.write_str("the server gave a frame's length in too many bytes"),
            Self::BadFragment => f.write_str("the server sent a fragment out of place"),
            Self::ControlTooLong => f.write_str("the server sent a control frame over 125 bytes"),
            Self::TooLarge => f.write_str("the server sent a frame or message over the limit"),
            Self::TooManyFrames => f.write_str("the server sent too many frames with no message"),
            Self::InvalidUtf8 => f.write_str("a text message or close reason isn't valid UTF-8"),
            Self::BadClose => f.write_str("a close frame is malformed or has a reserved code"),
            Self::Closed => f.write_str("the WebSocket connection is closed"),
            Self::Entropy => f.write_str("WebSocket randomness unavailable"),
            Self::Io(error) => write!(f, "the WebSocket connection failed ({error})"),
            Self::UnexpectedEof => {
                f.write_str("the stream ended in the middle of the handshake or a frame")
            }
        }
    }
}

impl error::Error for WsError {
    fn source(&self) -> Option<&(dyn error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            _ => None,
        }
    }
}
