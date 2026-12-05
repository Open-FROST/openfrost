//! This module holds the request and writes it in HTTP/1.1's wire form.

use ofw_codec::base64;

use crate::field::{is_field_value, is_token, is_visible_ascii};
use crate::HttpError;

/// The client writes these four headers itself, so [`Request::headers`] may not repeat any of
/// the four names. A second copy would leave the server to choose between two values.
const OWN_HEADERS: [&str; 4] = ["Host", "Content-Length", "Connection", "Transfer-Encoding"];

const AUTHORIZATION: &str = "Authorization";

/// A `CONNECT` response opens a tunnel and has no body, which `exchange` can't express, so the
/// method is refused.
const CONNECT: &str = "CONNECT";

/// This is one HTTP/1.1 request.
///
/// `Request` has no `Debug`, so a log can't print the credentials that [`Request::basic_auth`]
/// adds.
#[derive(Clone, PartialEq, Eq)]
pub struct Request {
    /// This is the method, such as `GET` or `POST`.
    pub method: &'static str,
    /// This is the target, such as `/` or `/wallet/name`, already percent-encoded.
    pub path: String,
    /// This is the `Host` header's value, such as `127.0.0.1:8332`.
    pub host: String,
    /// These are the headers sent after `Host`, in order. The client adds `Content-Length` and
    /// `Connection: close` after the last of these headers.
    pub headers: Vec<(String, String)>,
    /// This is the body, which may be empty.
    pub body: Vec<u8>,
}

impl Request {
    /// `basic_auth` sets the `Authorization` header for HTTP Basic auth (RFC 7617), and replaces
    /// any earlier `Authorization` header.
    ///
    /// The server splits the credentials at the first colon, so `user` must hold no colon. A
    /// colon in `user` moves the split, and the server reads the rest of the name as part of the
    /// password.
    pub fn basic_auth(&mut self, user: &str, password: &str) {
        let credentials = base64::encode(format!("{user}:{password}").as_bytes());
        self.headers
            .retain(|(name, _)| !name.eq_ignore_ascii_case(AUTHORIZATION));
        self.headers
            .push((AUTHORIZATION.into(), format!("Basic {credentials}")));
    }

    /// This gives the request's bytes as they go on the wire, or [`HttpError::InvalidRequest`]
    /// when a field would break the request's framing.
    pub(crate) fn to_bytes(&self) -> Result<Vec<u8>, HttpError> {
        if !self.is_sendable() {
            return Err(HttpError::InvalidRequest);
        }
        let mut head = format!("{} {} HTTP/1.1\r\n", self.method, self.path);
        head += &format!("Host: {}\r\n", self.host);
        for (name, value) in &self.headers {
            head += &format!("{name}: {value}\r\n");
        }
        head += &format!("Content-Length: {}\r\n", self.body.len());
        head += "Connection: close\r\n\r\n";
        let mut bytes = head.into_bytes();
        bytes.extend_from_slice(&self.body);
        Ok(bytes)
    }

    /// This says whether every field can be written without changing where a line or the request
    /// ends.
    fn is_sendable(&self) -> bool {
        let header_is_sendable = |(name, value): &(String, String)| {
            is_token(name.as_bytes())
                && is_field_value(value.as_bytes())
                && !OWN_HEADERS.iter().any(|own| own.eq_ignore_ascii_case(name))
        };
        is_token(self.method.as_bytes())
            && self.method != CONNECT
            && is_visible_ascii(self.path.as_bytes())
            && is_visible_ascii(self.host.as_bytes())
            && self.headers.iter().all(header_is_sendable)
    }
}
