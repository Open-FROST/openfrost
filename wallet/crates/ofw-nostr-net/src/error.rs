use ofw_tls::TlsError;
use ofw_ws::WsError;
use std::{fmt, io};

/// Driver errors never include relay text, request paths or event contents.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    /// The URL or the supplied address failed validation.
    InvalidUrl,
    /// The connection did not complete within the connection window.
    Unreachable,
    /// The platform lacks the TLS backend.
    Unsupported,
    /// The TLS handshake or certificate check failed.
    Tls,
    /// TCP or the underlying transport failed.
    Io(io::ErrorKind),
    /// A connected operation exhausted its deadline.
    TimedOut,
    /// The upgrade or WebSocket framing failed.
    WebSocket,
    /// The peer closed the socket or the caller already closed the connection.
    Closed,
    /// The relay sent a binary message.
    Binary,
    /// A frame or message exceeded the relay limit.
    TooLarge,
    /// An outgoing request or relay reply failed a session check.
    Protocol(ofw_nostr::Error),
    /// The command queue filled. The caller can try again after it drains.
    Full,
    /// The worker thread panicked.
    Worker,
    /// A pool exceeded its worker limit.
    TooManyRelays,
    /// A WebSocket key, frame mask or retry jitter draw failed.
    Entropy,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Nostr relay error ({self:?})")
    }
}

impl std::error::Error for Error {}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        match error.kind() {
            io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut => Self::TimedOut,
            kind => Self::Io(kind),
        }
    }
}

impl From<TlsError> for Error {
    fn from(error: TlsError) -> Self {
        match error {
            TlsError::Io(e) => e.into(),
            TlsError::UnsupportedPlatform => Self::Unsupported,
            _ => Self::Tls,
        }
    }
}

impl From<WsError> for Error {
    fn from(error: WsError) -> Self {
        match error {
            WsError::Io(e) => e.into(),
            WsError::Entropy => Self::Entropy,
            WsError::Closed => Self::Closed,
            WsError::TooLarge => Self::TooLarge,
            WsError::UnexpectedEof => Self::Io(io::ErrorKind::UnexpectedEof),
            _ => Self::WebSocket,
        }
    }
}
