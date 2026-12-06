//! This module reads a response strictly, within the limits in [`Limits`].

use std::fmt;
use std::io::{BufRead, BufReader, Read};

use crate::body::{read_body, read_chunked};
use crate::field::{is_field_value, is_token};
use crate::line::{read_line, strip_cr, Retry};
use crate::{HttpError, Limits};

/// A header section, or a chunked body's trailers, may hold at most this many fields. Each field
/// costs more memory than its bytes on the wire, so the count is limited as well as the bytes.
const MAX_FIELDS: usize = 100;

/// The client never asks to switch protocols, so a 101 response fails. The bytes after a 101
/// belong to another protocol (RFC 9110 section 15.2.2).
const SWITCHING_PROTOCOLS: u16 = 101;

/// A response with either status never carries a body (RFC 9110 sections 15.3.5 and 15.4.5).
const NO_CONTENT: u16 = 204;
const NOT_MODIFIED: u16 = 304;

/// This is one HTTP/1.1 response.
///
/// Its [`Debug`](fmt::Debug) shows the status, the header names and the body's length. The header
/// values and the body may hold private data, such as the descriptors that `listdescriptors`
/// gives, so `Debug` leaves them out of any log.
#[derive(Clone, PartialEq, Eq)]
pub struct Response {
    /// This is the status code, from 200 to 599. Interim 1xx responses are skipped.
    pub status: u16,
    /// These are the headers, in the server's order, with each name as the server wrote the name
    /// and each value without its surrounding spaces. A chunked body's trailers are dropped.
    pub headers: Vec<(String, String)>,
    /// This is the body, with any chunked framing removed.
    pub body: Vec<u8>,
}

impl fmt::Debug for Response {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let names: Vec<&str> = self.headers.iter().map(|(name, _)| name.as_str()).collect();
        f.debug_struct("Response")
            .field("status", &self.status)
            .field("header_names", &names)
            .field("body_len", &self.body.len())
            .finish()
    }
}

/// This is a status line and its headers.
struct Head {
    is_http_1_0: bool,
    status: u16,
    headers: Vec<(String, String)>,
}

/// This is how the body's end is found.
enum Framing {
    Empty,
    Length(u64),
    Chunked,
    UntilClose,
}

/// This reads a response from `stream`. `to_head` says whether the request was a `HEAD`, whose
/// response has no body.
pub(crate) fn read<S: Read>(
    stream: Retry<S>,
    to_head: bool,
    limits: Limits,
) -> Result<Response, HttpError> {
    let mut reader = BufReader::new(stream);
    let mut header_budget = limits.max_header_bytes;
    let head = loop {
        let head = read_head(&mut reader, &mut header_budget)?;
        match head.status {
            SWITCHING_PROTOCOLS => return Err(HttpError::BadStatusLine),
            100..=199 => check_interim(&head)?,
            _ => break head,
        }
    };
    let max_body = limits.max_body_bytes;
    let mut body = Vec::new();
    match framing(&head, to_head)? {
        Framing::Empty => {}
        Framing::Length(length) => read_body(&mut reader, &mut body, Some(length), max_body)?,
        Framing::Chunked => read_chunked(&mut reader, &mut body, &mut header_budget, max_body)?,
        Framing::UntilClose => read_body(&mut reader, &mut body, None, max_body)?,
    }
    Ok(Response {
        status: head.status,
        headers: head.headers,
        body,
    })
}

/// This reads a status line and the headers after the status line.
fn read_head<R: BufRead>(reader: &mut R, budget: &mut usize) -> Result<Head, HttpError> {
    let line = read_header_line(reader, budget, HttpError::BadStatusLine)?;
    let (is_http_1_0, status) = parse_status_line(&line)?;
    let headers = read_fields(reader, budget)?;
    Ok(Head {
        is_http_1_0,
        status,
        headers,
    })
}

/// This reads a status line such as `HTTP/1.1 200 OK` (RFC 9112 section 4), and gives whether
/// the version is HTTP/1.0, and the status.
fn parse_status_line(line: &[u8]) -> Result<(bool, u16), HttpError> {
    let is_http_1_0 = match line.get(..9) {
        Some(b"HTTP/1.1 ") => false,
        Some(b"HTTP/1.0 ") => true,
        _ => return Err(HttpError::BadStatusLine),
    };
    let (code, reason) = line[9..]
        .split_at_checked(3)
        .ok_or(HttpError::BadStatusLine)?;
    let reason_is_valid = reason.is_empty() || (reason[0] == b' ' && is_field_value(reason));
    match code {
        [b'1'..=b'5', b'0'..=b'9', b'0'..=b'9'] if reason_is_valid => {
            let status = code
                .iter()
                .fold(0, |status, digit| status * 10 + u16::from(digit - b'0'));
            Ok((is_http_1_0, status))
        }
        _ => Err(HttpError::BadStatusLine),
    }
}

/// This reads header lines up to the empty line that ends the header section.
pub(crate) fn read_fields<R: BufRead>(
    reader: &mut R,
    budget: &mut usize,
) -> Result<Vec<(String, String)>, HttpError> {
    let mut fields = Vec::new();
    loop {
        let line = read_header_line(reader, budget, HttpError::BadHeader)?;
        if line.is_empty() {
            return Ok(fields);
        }
        if fields.len() == MAX_FIELDS {
            return Err(HttpError::HeaderTooLarge);
        }
        fields.push(parse_field(&line)?);
    }
}

/// This reads one header line such as `Content-Length: 5`. A folded line starts with a space or
/// a tab, so its name fails the token check and the line is refused.
fn parse_field(line: &[u8]) -> Result<(String, String), HttpError> {
    let colon = line
        .iter()
        .position(|&byte| byte == b':')
        .ok_or(HttpError::BadHeader)?;
    let (name, value) = (&line[..colon], &line[colon + 1..]);
    if !is_token(name) || !is_field_value(value) {
        return Err(HttpError::BadHeader);
    }
    let name = std::str::from_utf8(name).map_err(|_| HttpError::BadHeader)?;
    let value = std::str::from_utf8(value.trim_ascii()).map_err(|_| HttpError::BadHeader)?;
    Ok((name.to_owned(), value.to_owned()))
}

/// An interim (1xx) response exists only in HTTP/1.1 (RFC 9110 section 15.2) and must carry
/// neither `Content-Length` nor `Transfer-Encoding` (RFC 9110 section 8.6 and RFC 9112 section
/// 6.1).
fn check_interim(head: &Head) -> Result<(), HttpError> {
    if head.is_http_1_0 {
        return Err(HttpError::BadStatusLine);
    }
    let lengths = values(&head.headers, "Content-Length");
    let codings = values(&head.headers, "Transfer-Encoding");
    if lengths.len() > 1 || (!lengths.is_empty() && !codings.is_empty()) {
        return Err(HttpError::ConflictingLength);
    }
    if !lengths.is_empty() || !codings.is_empty() {
        return Err(HttpError::BadHeader);
    }
    Ok(())
}

/// This finds how the body ends (RFC 9112 section 6.3). Framing that two parsers could read in
/// two ways is refused, so the client and any proxy always agree where the body ends.
fn framing(head: &Head, to_head: bool) -> Result<Framing, HttpError> {
    let lengths = values(&head.headers, "Content-Length");
    let codings = values(&head.headers, "Transfer-Encoding");
    if lengths.len() > 1 || (!lengths.is_empty() && !codings.is_empty()) {
        return Err(HttpError::ConflictingLength);
    }
    // HTTP/1.0 has no transfer codings, so RFC 9112 section 6.1 calls such framing faulty.
    if head.is_http_1_0 && !codings.is_empty() {
        return Err(HttpError::BadHeader);
    }
    let length = lengths
        .first()
        .map(|value| parse_length(value))
        .transpose()?;
    // A 204 response must carry no transfer coding and no body (RFC 9112 section 6.1 and RFC 9110
    // section 8.6). `Content-Length: 0` is tolerated, because both parsers agree the body is empty.
    if head.status == NO_CONTENT {
        if !codings.is_empty() || length.is_some_and(|length| length != 0) {
            return Err(HttpError::BadHeader);
        }
        return Ok(Framing::Empty);
    }
    // A HEAD or 304 response may name the codings a GET would have used (RFC 9112 section 6.1).
    if to_head || head.status == NOT_MODIFIED {
        return Ok(Framing::Empty);
    }
    match (codings.as_slice(), length) {
        ([], Some(length)) => Ok(Framing::Length(length)),
        ([], None) => Ok(Framing::UntilClose),
        ([coding], _) if coding.eq_ignore_ascii_case("chunked") => Ok(Framing::Chunked),
        _ => Err(HttpError::BadHeader),
    }
}

/// This gives the value of every header named `name`, in order. Names match in any case.
fn values<'a>(headers: &'a [(String, String)], name: &str) -> Vec<&'a str> {
    headers
        .iter()
        .filter(|(each, _)| each.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
        .collect()
}

/// A length is one or more digits and nothing else. The digits are checked first, because
/// `u64::from_str` would also take a leading `+`.
fn parse_length(value: &str) -> Result<u64, HttpError> {
    if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(HttpError::BadHeader);
    }
    value.parse().map_err(|_| HttpError::BadHeader)
}

/// This reads one header-section line, which must end in CRLF, and gives the line without its
/// CRLF. A line past the budget fails as [`HttpError::HeaderTooLarge`], and a line without its
/// CR fails as `malformed`.
fn read_header_line<R: BufRead>(
    reader: &mut R,
    budget: &mut usize,
    malformed: HttpError,
) -> Result<Vec<u8>, HttpError> {
    let line = read_line(reader, budget)?.ok_or(HttpError::HeaderTooLarge)?;
    strip_cr(line).ok_or(malformed)
}
