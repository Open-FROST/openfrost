//! This crate speaks HTTP/1.1 over any stream, one request per connection.
//!
//! [`exchange`] writes a [`Request`] to a stream and reads the [`Response`]. The wallet talks to
//! servers it doesn't control, so the response is parsed strictly, and every part of the response
//! has a limit in [`Limits`].
//!
//! - The request always sends `Connection: close`, so the server closes the connection after
//!   its response. A request body is never chunked. The request sends `Content-Length` when the
//!   body isn't empty or the method expects a body. An empty `GET`, `HEAD`, `DELETE`, `OPTIONS`
//!   or `TRACE` request omits `Content-Length`.
//! - Credentials from [`Request::basic_auth`] stay in an `ofw_secret::Secret` apart from plain
//!   headers. The client builds the serialized request head in a fixed-capacity `Secret` and wipes
//!   that buffer before writing the body or reading the response.
//! - A response may give its body's length with `Content-Length` or with
//!   `Transfer-Encoding: chunked`, or end the body by closing the connection. A response that
//!   gives both, or two lengths, fails with [`HttpError::ConflictingLength`], and the client never
//!   guesses which one the server meant.
//! - Folded header lines, malformed lengths, and non-chunked transfer codings outside HTTP/1.1
//!   `HEAD` and 304 responses fail with [`HttpError::BadHeader`].
//! - A stream that ends before the response does fails with [`HttpError::UnexpectedEof`], and no
//!   partial response is returned.
//! - The header section and the body each have a limit, which the client checks before keeping
//!   the bytes. A server can't make the client hold more bytes than the limits allow.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod body;
mod field;
mod line;
mod request;
mod response;

use std::fmt;
use std::io::{self, Read, Write};

use crate::line::Retry;

pub use request::Request;
pub use response::Response;

/// These limits bound how much of a response the client reads and keeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// This is the most bytes the header section may hold, from the status line to the empty line
    /// that ends the section. Skipped interim responses and a chunked body's trailers count
    /// toward the same total. Each section may also hold at most 100 fields.
    pub max_header_bytes: usize,
    /// This is the most bytes the body may take as the body arrives. A chunked body's size lines
    /// and line ends count too, so a server can't pad the body with tiny chunks.
    pub max_body_bytes: usize,
}

impl Default for Limits {
    /// The defaults allow a 64 KiB header section and a 32 MiB body.
    fn default() -> Self {
        Self {
            max_header_bytes: 64 * 1024,
            max_body_bytes: 32 * 1024 * 1024,
        }
    }
}

/// This is why an exchange failed.
#[derive(Debug)]
pub enum HttpError {
    /// The stream failed while the client wrote the request or read the response. Only the kind
    /// and the OS error code of the stream error survive, so a custom payload never leaks request
    /// bytes.
    Io(io::Error),
    /// The stream ended before the response was complete.
    UnexpectedEof,
    /// The response's header section is longer than [`Limits::max_header_bytes`], or holds more
    /// than 100 fields.
    HeaderTooLarge,
    /// The response's body is longer than [`Limits::max_body_bytes`].
    BodyTooLarge,
    /// The response doesn't start with an HTTP/1.1 or HTTP/1.0 status line, uses HTTP/1.0 for a
    /// 1xx status, or gives 101 Switching Protocols. The client never asks to switch protocols.
    BadStatusLine,
    /// A header isn't valid. Folded lines, malformed lengths and forbidden framing headers on 1xx
    /// or 204 responses give this error. Non-chunked transfer codings also give this error, except
    /// on HTTP/1.1 `HEAD` and 304 responses.
    BadHeader,
    /// The response gives its body's length more than once, such as with both `Content-Length`
    /// and `Transfer-Encoding`.
    ConflictingLength,
    /// A chunk of a chunked body isn't valid.
    BadChunk,
    /// A request field would break the request's framing or target. The client refuses line breaks
    /// or forbidden control bytes in headers. It refuses `#` fragments in the path and paths not
    /// starting with `/`, except `*` for `OPTIONS`. It refuses an empty host and any userinfo
    /// (`@`) or path marks (`/`, `?`, `#`) in the host. It refuses client-owned headers (`Host`,
    /// `Content-Length`, `Connection`, `Transfer-Encoding` or `Authorization`) in
    /// [`Request::headers`]. It also refuses `CONNECT` and a `TRACE` with a body or credentials.
    /// [`Request::basic_auth`] refuses a colon in the user, overflowing lengths or a failed
    /// allocation.
    InvalidRequest,
}

impl fmt::Display for HttpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "the connection failed, because {error}"),
            Self::UnexpectedEof => write!(f, "the connection closed before the response ended"),
            Self::HeaderTooLarge => write!(f, "the response's header section is over the limit"),
            Self::BodyTooLarge => write!(f, "the response's body is over the limit"),
            Self::BadStatusLine => write!(f, "the response's status line isn't valid"),
            Self::BadHeader => write!(f, "the response holds a header that isn't valid"),
            Self::ConflictingLength => write!(f, "the response gives its length more than once"),
            Self::BadChunk => write!(f, "the response holds a chunk that isn't valid"),
            Self::InvalidRequest => write!(f, "the request holds a field that can't be sent"),
        }
    }
}

impl std::error::Error for HttpError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            _ => None,
        }
    }
}

impl From<io::Error> for HttpError {
    /// A stream that reports a truncated read, such as a TLS stream closed without its closing
    /// message, gives [`HttpError::UnexpectedEof`]. Every other stream error keeps only its kind
    /// and its OS error code, dropping any custom payload.
    fn from(error: io::Error) -> Self {
        if error.kind() == io::ErrorKind::UnexpectedEof {
            return Self::UnexpectedEof;
        }
        let sanitized = match error.raw_os_error() {
            Some(code) => io::Error::from_raw_os_error(code),
            None => io::Error::from(error.kind()),
        };
        drop(error);
        Self::Io(sanitized)
    }
}

/// `exchange` writes `request` to `stream`, then reads and returns the server's response.
///
/// The stream must block. A read timeout set on the stream shows up as [`HttpError::Io`], and
/// without a timeout a server that stops sending holds the client forever. A body with no length
/// ends where the stream ends, so a TLS stream must report a close without TLS's closing message
/// as an error. Otherwise a cut-short body looks complete.
///
/// `exchange` skips valid HTTP/1.1 interim responses (1xx, except 101) that carry neither
/// `Content-Length` nor `Transfer-Encoding`. A `HEAD` or 304 response carries no body, even with
/// a valid `Content-Length` or an HTTP/1.1 transfer coding. Conflicting lengths, malformed
/// lengths, HTTP/1.0 transfer codings and forbidden 204 framing headers still fail before that
/// check. A 204 response carries no body and refuses any transfer coding or non-zero
/// `Content-Length`.
///
/// The request head holds the credentials from [`Request::basic_auth`]. `exchange` wipes its own
/// copy of the head before writing the body and before reading the response. A stream that keeps
/// written bytes in a buffer of its own, such as `std::io::BufWriter`, keeps a copy that
/// `exchange` can't wipe. So the stream must pass each write straight through, or wipe its own
/// buffer. The stream must also keep written bytes out of its errors, because nothing wipes a
/// dropped error payload.
pub fn exchange<S: Read + Write>(
    stream: &mut S,
    request: &Request,
    limits: Limits,
) -> Result<Response, HttpError> {
    let mut stream = Retry(stream);
    request.write_head(&mut stream)?;
    stream.write_all(&request.body)?;
    stream.flush()?;
    response::read(stream, request.method == "HEAD", limits)
}
