//! This module holds the request and writes its HTTP/1.1 wire form.

use ofw_codec::base64;
use ofw_secret::{wipe, Secret};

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

const AUTHORIZATION: &str = "Authorization";
const BASIC_PREFIX: &[u8] = b"Basic ";

/// A `CONNECT` response opens a tunnel and has no body, which `exchange` can't express, so the
/// method is refused.
const CONNECT: &str = "CONNECT";

/// A `TRACE` request must carry no body (RFC 9110 section 9.3.8).
const TRACE: &str = "TRACE";

/// These methods don't expect a request body, so an empty request leaves out `Content-Length`
/// (RFC 9110 section 8.6).
const BODYLESS_METHODS: [&str; 5] = ["GET", "HEAD", "DELETE", "OPTIONS", "TRACE"];

/// A decimal `usize` needs at most 20 ASCII digits on 64-bit targets and 39 on 128-bit targets.
const MAX_USIZE_DIGITS: usize = 40;

/// This is one HTTP/1.1 request.
///
/// Credentials added through [`Request::basic_auth`] stay in a [`Secret`], apart from
/// [`Request::headers`], and dropping the request wipes their memory. `Request` has no `Clone`,
/// because duplicating a request would copy its secret.
///
/// `Request` has no `Debug` either, so a log can't print its path, headers or body. Those may hold
/// private data, such as the descriptors in an `importdescriptors` call. This code doesn't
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
    /// `OPTIONS` also accepts `*`. Fragments (`#`) are refused.
    pub path: String,
    /// This is the `Host` header's value, such as `127.0.0.1:8332`. Userinfo (`@`) and path,
    /// query or fragment marks (`/`, `?`, `#`) are refused.
    pub host: String,
    /// These are the plain headers sent after `Host`, in order. The client adds `Authorization`
    /// from [`Request::basic_auth`], `Content-Length` when the request carries or expects a body,
    /// and `Connection: close`.
    pub headers: Vec<(String, String)>,
    /// This is the body, which may be empty.
    pub body: Vec<u8>,
    /// This holds the `Authorization` header's value in a [`Secret`], apart from plain headers, so
    /// credentials never sit in a plain `String` and are wiped on drop.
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

    /// `basic_auth` sets the `Authorization` header for HTTP Basic auth (RFC 7617), and replaces
    /// any earlier `Authorization` header.
    ///
    /// Pass passwords from a [`Secret`] through [`Secret::as_bytes`] so credentials never sit in a
    /// plain `String`. The combined `user:password` bytes are built in a temporary [`Secret`] that
    /// wipes itself before `basic_auth` returns, and the base64 header value stays in a [`Secret`]
    /// apart from [`Request::headers`].
    ///
    /// The server splits the credentials at the first colon, so `user` must hold no colon. A
    /// colon in `user` moves the split, and the server reads the rest of the name as part of the
    /// password.
    pub fn basic_auth(&mut self, user: &[u8], password: &[u8]) {
        let raw_len = user
            .len()
            .checked_add(1)
            .and_then(|len| len.checked_add(password.len()))
            .expect("credentials length overflows usize");
        let encoded_len =
            base64::encoded_len(raw_len).expect("encoded credentials length overflows usize");
        let auth_len = BASIC_PREFIX
            .len()
            .checked_add(encoded_len)
            .expect("Authorization header length overflows usize");

        let mut raw = Secret::with_capacity(raw_len);
        raw.push_bytes(user)
            .expect("raw credentials buffer holds user");
        raw.push(b':').expect("raw credentials buffer holds colon");
        raw.push_bytes(password)
            .expect("raw credentials buffer holds password");

        let mut auth = Secret::with_capacity(auth_len);
        auth.push_bytes(BASIC_PREFIX)
            .expect("Authorization buffer holds scheme prefix");
        base64::encode_into(raw.as_bytes(), &mut auth)
            .expect("Authorization buffer holds encoded credentials");
        drop(raw);

        let mut index = 0;
        while index < self.headers.len() {
            if self.headers[index].0.eq_ignore_ascii_case(AUTHORIZATION) {
                let (_, value) = self.headers.remove(index);
                let mut bytes = value.into_bytes();
                wipe(&mut bytes);
            } else {
                index += 1;
            }
        }
        self.authorization = Some(auth);
    }

    /// This writes the request's start line and headers into a fixed-capacity [`Secret`] as they
    /// go on the wire, or gives [`HttpError::InvalidRequest`] when a field would break the
    /// request's framing.
    ///
    /// The head is laid out twice from one list of parts. The first pass sums the length, so the
    /// buffer is allocated once at its exact size and never grows.
    pub(crate) fn head_secret(&self) -> Result<Secret, HttpError> {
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
        let mut head = Secret::with_capacity(total.ok_or(HttpError::InvalidRequest)?);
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
            && self.method != CONNECT
            && (self.method != TRACE || self.body.is_empty())
            && path_is_valid
            && host_is_valid
            && auth_is_valid
            && self.headers.iter().all(header_is_sendable)
    }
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
    use super::{format_usize, Request, MAX_USIZE_DIGITS};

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
        request.basic_auth(b"Aladdin", b"open sesame");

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
}
