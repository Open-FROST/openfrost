//! This module holds the request and writes its HTTP/1.1 wire form.

use std::io::Write;

use ofw_codec::base64;
use ofw_secret::Secret;

use crate::field::{is_field_value, is_token, is_visible_ascii};
use crate::HttpError;

/// The client writes these five headers itself, so [`Request::headers`] may not carry any of the
/// five names. A second copy would leave the server to choose between two values, and
/// `Authorization` holds credentials that must stay out of plain strings.
const OWN_HEADERS: [&str; 5] = [
    "Host",
    "Content-Length",
    "Connection",
    "Transfer-Encoding",
    "Authorization",
];

/// This starts the `Authorization` value for HTTP Basic auth.
const BASIC_PREFIX: &[u8] = b"Basic ";

/// This joins the user and the password. The server splits the credentials at the first colon
/// (RFC 7617 section 2).
const SEPARATOR: &[u8] = b":";

/// A `CONNECT` response opens a tunnel and has no body, which `exchange` can't express, so the
/// method is refused.
const CONNECT: &str = "CONNECT";

/// A `TRACE` request must carry no body and no credentials (RFC 9110 section 9.3.8).
const TRACE: &str = "TRACE";

/// These methods don't expect a request body, so an empty request leaves out `Content-Length`
/// (RFC 9110 section 8.6).
const BODYLESS_METHODS: [&str; 5] = ["GET", "HEAD", "DELETE", "OPTIONS", "TRACE"];

/// A decimal `usize` needs at most 20 ASCII digits on 64-bit targets and 39 on 128-bit targets.
const MAX_USIZE_DIGITS: usize = 40;

/// This is one HTTP/1.1 request.
///
/// Credentials added through [`Request::basic_auth`] stay in a [`Secret`], apart from
/// [`Request::headers`], and dropping the request wipes their memory. Nothing wipes the path,
/// host, plain headers or body. Only the credentials from `basic_auth` live in a [`Secret`], so
/// every other field must hold no secret.
///
/// `Request` has no `Clone` and no getter for the credentials. This code doesn't compile.
///
/// ```compile_fail
/// let request = ofw_http::Request::new("GET", "127.0.0.1:8332", "/");
/// let _ = request.clone();
/// ```
///
/// `Request` has no `Debug` either, so callers can't format a whole request into a log. Its path,
/// host, headers and body may hold private data, such as the descriptors in an
/// `importdescriptors` call. Callers also keep those fields out of logs. This code doesn't
/// compile.
///
/// ```compile_fail
/// let request = ofw_http::Request::new("GET", "127.0.0.1:8332", "/");
/// println!("{request:?}");
/// ```
pub struct Request {
    /// This is the method, such as `GET` or `POST`.
    pub method: &'static str,
    /// This is the target in origin form, such as `/` or `/wallet/name`, already percent-encoded.
    /// `OPTIONS` also accepts `*`. Fragments (`#`) are refused. Nothing wipes this `String`, so
    /// the path must hold no secret.
    pub path: String,
    /// This is the `Host` header's value, such as `127.0.0.1:8332`. Userinfo (`@`) and path,
    /// query or fragment marks (`/`, `?`, `#`) are refused. Nothing wipes this `String`, so the
    /// host must hold no secret.
    pub host: String,
    /// These are the plain headers sent after `Host`, in order. The client adds `Content-Length`
    /// when the request carries or expects a body, `Connection: close`, and `Authorization` from
    /// [`Request::basic_auth`]. Nothing wipes these strings, so a header must never carry a
    /// credential or any other secret.
    pub headers: Vec<(String, String)>,
    /// This is the body, which may be empty. Nothing wipes the body, so the body must never carry
    /// a secret.
    pub body: Vec<u8>,
    /// This holds the `Authorization` header's value in a [`Secret`], apart from plain headers.
    /// Credentials never sit in a plain `String`, and dropping the request wipes their memory.
    authorization: Option<Secret>,
}

impl Request {
    /// `new` builds a request with no headers, no credentials and an empty body.
    pub fn new(method: &'static str, host: impl Into<String>, path: impl Into<String>) -> Self {
        Self {
            method,
            path: path.into(),
            host: host.into(),
            headers: Vec::new(),
            body: Vec::new(),
            authorization: None,
        }
    }

    /// `basic_auth` sets the credentials for HTTP Basic auth (RFC 7617), and replaces any that an
    /// earlier call set.
    ///
    /// Lend a password from a [`Secret`] through [`Secret::as_bytes`], so the password never sits
    /// in a plain `String`. The joined `user:password` is built in a temporary [`Secret`] that
    /// wipes itself before `basic_auth` returns. The header's value stays in a [`Secret`] apart
    /// from [`Request::headers`], and a plain `Authorization` header there is refused when the
    /// request is sent.
    ///
    /// Bitcoin Core's `.cookie` file holds `__cookie__:` followed by the password. Split the file
    /// at the first colon, then pass the part before as `user` and the part after as `password`.
    ///
    /// # Errors
    ///
    /// The server splits the credentials at the first colon, so a colon in `user` gives
    /// [`HttpError::InvalidRequest`]. Overflowing lengths or a failed allocation also give
    /// [`HttpError::InvalidRequest`]. In every failure case, earlier credentials stay in place.
    pub fn basic_auth(&mut self, user: &[u8], password: &[u8]) -> Result<(), HttpError> {
        if user.iter().any(|byte| SEPARATOR.contains(byte)) {
            return Err(HttpError::InvalidRequest);
        }
        let joined = join_credentials(user, password)?;
        #[cfg(test)]
        let mut joined = joined;
        #[cfg(test)]
        ofw_secret::watch::watch(&mut joined);
        let value_len = base64::encoded_len(joined.len())
            .and_then(|len| len.checked_add(BASIC_PREFIX.len()))
            .ok_or(HttpError::InvalidRequest)?;
        let mut value =
            Secret::try_with_capacity(value_len).map_err(|_| HttpError::InvalidRequest)?;
        value
            .push_bytes(BASIC_PREFIX)
            .map_err(|_| HttpError::InvalidRequest)?;
        base64::encode_into(joined.as_bytes(), &mut value)
            .map_err(|_| HttpError::InvalidRequest)?;
        #[cfg(test)]
        if let Some(old) = self.authorization.as_mut() {
            ofw_secret::watch::watch(old);
        }
        self.authorization = Some(value);
        Ok(())
    }

    /// This writes the head to `stream` from a [`Secret`], which is wiped before `write_head`
    /// returns, whether the write succeeds or fails. The head holds the credentials, and its
    /// buffer can't outlive this call.
    pub(crate) fn write_head(&self, stream: &mut impl Write) -> Result<(), HttpError> {
        let head = self.head_secret()?;
        #[cfg(test)]
        let mut head = head;
        #[cfg(test)]
        ofw_secret::watch::watch(&mut head);
        stream.write_all(head.as_bytes())?;
        Ok(())
    }

    /// This writes the request's start line and headers into a fixed-capacity [`Secret`] in wire
    /// form. An invalid request or a failed allocation gives [`HttpError::InvalidRequest`].
    ///
    /// The head is laid out twice from one list of parts. The first pass sums the length, so the
    /// buffer is allocated once at its exact size and never grows.
    fn head_secret(&self) -> Result<Secret, HttpError> {
        if !self.is_sendable() {
            return Err(HttpError::InvalidRequest);
        }
        let mut length_buf = [0u8; MAX_USIZE_DIGITS];
        let content_length = (!self.body.is_empty() || !BODYLESS_METHODS.contains(&self.method))
            .then(|| format_usize(self.body.len(), &mut length_buf));

        let mut total = Some(0usize);
        self.head_parts(content_length, |part| {
            total = total.and_then(|sum| sum.checked_add(part.len()));
        });
        let total = total.ok_or(HttpError::InvalidRequest)?;
        let mut head = Secret::try_with_capacity(total).map_err(|_| HttpError::InvalidRequest)?;
        let mut fits = true;
        self.head_parts(content_length, |part| {
            fits = fits && head.push_bytes(part).is_ok();
        });
        if !fits {
            return Err(HttpError::InvalidRequest);
        }
        Ok(head)
    }

    /// This gives each part of the head to `emit`, in wire order.
    ///
    /// The credentials go in last, after every plain field, as the wallet's rule for network
    /// credentials asks.
    fn head_parts(&self, content_length: Option<&[u8]>, mut emit: impl FnMut(&[u8])) {
        let mut line = |parts: &[&[u8]]| {
            parts.iter().for_each(|part| emit(part));
            emit(b"\r\n");
        };
        line(&[
            self.method.as_bytes(),
            b" ",
            self.path.as_bytes(),
            b" HTTP/1.1",
        ]);
        line(&[b"Host: ", self.host.as_bytes()]);
        for (name, value) in &self.headers {
            line(&[name.as_bytes(), b": ", value.as_bytes()]);
        }
        if let Some(length) = content_length {
            line(&[b"Content-Length: ", length]);
        }
        line(&[b"Connection: close"]);
        if let Some(auth) = &self.authorization {
            line(&[b"Authorization: ", auth.as_bytes()]);
        }
        line(&[]);
    }

    /// This says whether every field can be written without changing where a line, the target or
    /// the request ends.
    fn is_sendable(&self) -> bool {
        let header_is_sendable = |(name, value): &(String, String)| {
            is_token(name.as_bytes())
                && is_field_value(value.as_bytes())
                && !OWN_HEADERS.iter().any(|own| own.eq_ignore_ascii_case(name))
        };
        let path_is_valid = is_visible_ascii(self.path.as_bytes())
            && (self.path.starts_with('/') || (self.method == "OPTIONS" && self.path == "*"))
            && !self.path.contains('#');
        let host_is_valid =
            is_visible_ascii(self.host.as_bytes()) && !self.host.contains(['@', '/', '?', '#']);
        let auth_is_valid = self
            .authorization
            .as_ref()
            .is_none_or(|value| is_field_value(value.as_bytes()));
        is_token(self.method.as_bytes())
            && !self.method.eq_ignore_ascii_case(CONNECT)
            && (!self.method.eq_ignore_ascii_case(TRACE)
                || (self.body.is_empty() && self.authorization.is_none()))
            && path_is_valid
            && host_is_valid
            && auth_is_valid
            && self.headers.iter().all(header_is_sendable)
    }
}

/// This joins `user` and `password` with [`SEPARATOR`] in a [`Secret`] of the exact length, or
/// gives [`HttpError::InvalidRequest`] when the length overflows or allocation fails.
fn join_credentials(user: &[u8], password: &[u8]) -> Result<Secret, HttpError> {
    let len = user
        .len()
        .checked_add(SEPARATOR.len())
        .and_then(|len| len.checked_add(password.len()))
        .ok_or(HttpError::InvalidRequest)?;
    let mut joined = Secret::try_with_capacity(len).map_err(|_| HttpError::InvalidRequest)?;
    for part in [user, SEPARATOR, password] {
        joined
            .push_bytes(part)
            .map_err(|_| HttpError::InvalidRequest)?;
    }
    Ok(joined)
}

/// This writes `value` as ASCII decimal digits into `buf` and gives the written slice.
fn format_usize(mut value: usize, buf: &mut [u8; MAX_USIZE_DIGITS]) -> &[u8] {
    let mut start = buf.len();
    loop {
        start -= 1;
        buf[start] = b'0' + (value % 10) as u8;
        value /= 10;
        if value == 0 {
            return &buf[start..];
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::{self, Read, Write};

    use ofw_secret::watch::{self, Wiped};
    use ofw_secret::{DropSnapshot, Secret};

    use super::{format_usize, Request, MAX_USIZE_DIGITS};
    use crate::{exchange, HttpError, Limits};

    const OK_RESPONSE: &[u8] = b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok";

    /// This stream checks during the first body write that the head's drop hook already ran.
    struct BodyCheckStream {
        written: Vec<u8>,
        head_done: bool,
        head_at_body: Option<(Vec<u8>, DropSnapshot)>,
        response: io::Cursor<&'static [u8]>,
    }

    impl BodyCheckStream {
        fn new() -> Self {
            Self {
                written: Vec::new(),
                head_done: false,
                head_at_body: None,
                response: io::Cursor::new(OK_RESPONSE),
            }
        }
    }

    impl Write for BodyCheckStream {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            if self.head_done && self.head_at_body.is_none() {
                let record = watch::take();
                assert_eq!(record.len(), 1, "head drop was recorded before body write");
                let after = record[0].after();
                self.head_at_body = Some((record[0].before.clone(), after));
            }
            self.written.extend_from_slice(buf);
            if !self.head_done && self.written.ends_with(b"\r\n\r\n") {
                self.head_done = true;
            }
            Ok(buf.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl Read for BodyCheckStream {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            self.response.read(buf)
        }
    }

    /// This stream stops after a fixed number of bytes so a test can fail a head write partway.
    struct FailingHeadStream {
        remaining: usize,
        written: usize,
    }

    impl Write for FailingHeadStream {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            if self.remaining == 0 {
                return Err(io::Error::new(io::ErrorKind::BrokenPipe, "stream closed"));
            }
            let take = buf.len().min(self.remaining);
            self.remaining -= take;
            self.written += take;
            Ok(take)
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl Read for FailingHeadStream {
        fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
            Ok(0)
        }
    }

    fn assert_wiped(wiped: &Wiped, expected_before: &[u8]) {
        assert_eq!(wiped.before, expected_before);
        assert_eq!(
            wiped.after(),
            DropSnapshot {
                len: 0,
                bytes: vec![0; expected_before.len()],
            }
        );
    }

    fn authed_post() -> Request {
        let mut request = Request::new("POST", "127.0.0.1:8332", "/wallet/hot");
        request.body = br#"{"id":1}"#.to_vec();
        request
            .basic_auth(b"Aladdin", b"open sesame")
            .expect("the user holds no colon");
        request
    }

    #[test]
    fn format_usize_matches_display() {
        let mut buf = [0u8; MAX_USIZE_DIGITS];
        for value in [0, 1, 9, 10, 42, 123_456_789, usize::MAX] {
            let expected = value.to_string();
            assert_eq!(format_usize(value, &mut buf), expected.as_bytes());
        }
    }

    #[test]
    fn head_secret_allocates_exact_capacity() {
        let mut request = Request::new("POST", "127.0.0.1:8332", "/wallet/hot");
        request
            .headers
            .push(("Content-Type".into(), "application/json".into()));
        request.body = br#"{"id":1}"#.to_vec();
        request
            .basic_auth(b"Aladdin", b"open sesame")
            .expect("the user holds no colon");

        let head = request.head_secret().expect("request is valid");
        assert_eq!(head.len(), head.capacity());
        assert_eq!(
            head.as_bytes(),
            b"POST /wallet/hot HTTP/1.1\r\n\
              Host: 127.0.0.1:8332\r\n\
              Content-Type: application/json\r\n\
              Content-Length: 8\r\n\
              Connection: close\r\n\
              Authorization: Basic QWxhZGRpbjpvcGVuIHNlc2FtZQ==\r\n\r\n"
        );
    }

    #[test]
    fn head_secret_refuses_malformed_authorization() {
        let mut request = Request::new("GET", "127.0.0.1:8332", "/");
        request.authorization = Some(Secret::from_bytes(b"Basic bad\r\nX: y"));
        let answer = request.head_secret();
        assert!(
            matches!(answer, Err(HttpError::InvalidRequest)),
            "malformed authorization gave {answer:?}"
        );
    }

    #[test]
    fn basic_auth_wipes_the_joined_credentials_before_returning() {
        watch::take();
        let mut request = Request::new("GET", "127.0.0.1:8332", "/");
        request
            .basic_auth(b"Aladdin", b"open sesame")
            .expect("credentials succeed");
        let record = watch::take();
        assert_eq!(record.len(), 1);
        assert_wiped(&record[0], b"Aladdin:open sesame");
    }

    #[test]
    fn replacing_basic_auth_wipes_the_previous_value() {
        let mut request = Request::new("GET", "127.0.0.1:8332", "/");
        request
            .basic_auth(b"Aladdin", b"open sesame")
            .expect("first credentials succeed");
        watch::take();
        request
            .basic_auth(b"alice", b"new password")
            .expect("second credentials succeed");
        let record = watch::take();
        assert_eq!(record.len(), 2);
        assert_wiped(&record[0], b"alice:new password");
        assert_wiped(&record[1], b"Basic QWxhZGRpbjpvcGVuIHNlc2FtZQ==");
    }

    #[test]
    fn exchange_wipes_the_head_before_writing_the_body() {
        let request = authed_post();
        let expected_head = request
            .head_secret()
            .expect("request is valid")
            .as_bytes()
            .to_vec();
        let mut stream = BodyCheckStream::new();
        watch::take();
        let response = exchange(&mut stream, &request, Limits::default()).expect("exchange works");
        assert_eq!(response.status, 200);
        assert_eq!(response.body, b"ok");
        let (before, after) = stream
            .head_at_body
            .expect("body write checked the head's wipe");
        assert_eq!(before, expected_head);
        assert_eq!(
            after,
            DropSnapshot {
                len: 0,
                bytes: vec![0; expected_head.len()],
            }
        );
        assert!(watch::take().is_empty());
    }

    #[test]
    fn a_failing_head_write_still_wipes_the_head() {
        const HEAD_BYTES_BEFORE_FAIL: usize = 16;
        let request = authed_post();
        let expected_head = request
            .head_secret()
            .expect("request is valid")
            .as_bytes()
            .to_vec();
        let mut stream = FailingHeadStream {
            remaining: HEAD_BYTES_BEFORE_FAIL,
            written: 0,
        };
        watch::take();
        let err = exchange(&mut stream, &request, Limits::default()).expect_err("write fails");
        assert!(
            matches!(err, HttpError::Io(ref io_err) if io_err.kind() == io::ErrorKind::BrokenPipe)
        );
        assert_eq!(stream.written, HEAD_BYTES_BEFORE_FAIL);
        let record = watch::take();
        assert_eq!(record.len(), 1);
        assert_wiped(&record[0], &expected_head);
    }
}
