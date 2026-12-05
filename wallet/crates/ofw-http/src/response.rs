//! This module reads a response strictly, within the limits in [`Limits`].

use std::io::{BufRead, BufReader, Read};

use crate::field::{is_field_value, is_token};
use crate::line::{read_line, strip_cr, Retry};
use crate::{HttpError, Limits};

/// A chunk-size line holds the size in hex and any extensions, which the client ignores. A longer
/// line fails as a bad chunk.
const MAX_CHUNK_LINE: usize = 4096;

/// This is the length of the CRLF that ends each chunk's data.
const CRLF_LEN: usize = 2;

/// A response with either status never carries a body (RFC 9110 sections 15.3.5 and 15.4.5).
const NO_CONTENT: u16 = 204;
const NOT_MODIFIED: u16 = 304;

/// This is one HTTP/1.1 response.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    /// This is the status code, from 200 to 599. Interim 1xx responses are skipped.
    pub status: u16,
    /// These are the headers, in the server's order, with each name as the server wrote the name
    /// and each value without its surrounding spaces. A chunked body's trailers are dropped.
    pub headers: Vec<(String, String)>,
    /// This is the body, with any chunked framing removed.
    pub body: Vec<u8>,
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
    stream: S,
    to_head: bool,
    limits: Limits,
) -> Result<Response, HttpError> {
    let mut reader = BufReader::new(Retry(stream));
    let mut header_budget = limits.max_header_bytes;
    let head = loop {
        let head = read_head(&mut reader, &mut header_budget)?;
        if head.status >= 200 {
            break head;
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
fn read_fields<R: BufRead>(
    reader: &mut R,
    budget: &mut usize,
) -> Result<Vec<(String, String)>, HttpError> {
    let mut fields = Vec::new();
    loop {
        let line = read_header_line(reader, budget, HttpError::BadHeader)?;
        if line.is_empty() {
            return Ok(fields);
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
    let text = |bytes: &[u8]| String::from_utf8(bytes.to_vec()).map_err(|_| HttpError::BadHeader);
    Ok((text(name)?, text(value.trim_ascii())?))
}

/// This finds how the body ends (RFC 9112 section 6.3). Framing that two parsers could read in
/// two ways is refused, so the client and any proxy always agree where the body ends.
fn framing(head: &Head, to_head: bool) -> Result<Framing, HttpError> {
    let lengths = values(&head.headers, "Content-Length");
    let codings = values(&head.headers, "Transfer-Encoding");
    if lengths.len() > 1 || (!lengths.is_empty() && !codings.is_empty()) {
        return Err(HttpError::ConflictingLength);
    }
    // HTTP/1.0 has no chunked coding, so RFC 9112 section 6.1 calls its framing faulty.
    let is_chunked = match codings.as_slice() {
        [] => false,
        [coding] if coding.eq_ignore_ascii_case("chunked") && !head.is_http_1_0 => true,
        _ => return Err(HttpError::BadHeader),
    };
    let length = lengths
        .first()
        .map(|value| parse_length(value))
        .transpose()?;
    if to_head || head.status == NO_CONTENT || head.status == NOT_MODIFIED {
        return Ok(Framing::Empty);
    }
    Ok(match (is_chunked, length) {
        (true, _) => Framing::Chunked,
        (false, Some(length)) => Framing::Length(length),
        (false, None) => Framing::UntilClose,
    })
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

/// This reads a chunked body (RFC 9112 section 7.1) onto `body`. Extensions are ignored. The
/// trailers count toward the header budget and are dropped.
fn read_chunked<R: BufRead>(
    reader: &mut R,
    body: &mut Vec<u8>,
    header_budget: &mut usize,
    max_body: usize,
) -> Result<(), HttpError> {
    loop {
        let size = read_chunk_size(reader)?;
        if size == 0 {
            read_fields(reader, header_budget)?;
            return Ok(());
        }
        read_body(reader, body, Some(size), max_body)?;
        let mut budget = CRLF_LEN;
        let end = read_line(reader, &mut budget)?.and_then(strip_cr);
        if end != Some(Vec::new()) {
            return Err(HttpError::BadChunk);
        }
    }
}

/// This reads a chunk-size line such as `1a;name=value` and gives the size.
fn read_chunk_size<R: BufRead>(reader: &mut R) -> Result<u64, HttpError> {
    let mut budget = MAX_CHUNK_LINE;
    let line = read_line(reader, &mut budget)?
        .and_then(strip_cr)
        .ok_or(HttpError::BadChunk)?;
    let digits = line
        .iter()
        .take_while(|byte| byte.is_ascii_hexdigit())
        .count();
    let (hex, extensions) = line.split_at(digits);
    let extensions_are_valid = is_field_value(extensions) && {
        let extensions = extensions.trim_ascii_start();
        extensions.is_empty() || extensions.starts_with(b";")
    };
    if hex.is_empty() || !extensions_are_valid {
        return Err(HttpError::BadChunk);
    }
    hex.iter()
        .try_fold(0u64, |size, &digit| {
            let digit = char::from(digit).to_digit(16)?;
            size.checked_mul(16)?.checked_add(u64::from(digit))
        })
        .ok_or(HttpError::BadChunk)
}

/// This moves `length` bytes from `reader` onto the end of `body`, or every byte up to the end of
/// the stream when `length` is `None`. A body longer than `limit` fails before the extra bytes
/// are kept, and a known length over `limit` fails before any byte is read.
fn read_body<R: BufRead>(
    reader: &mut R,
    body: &mut Vec<u8>,
    length: Option<u64>,
    limit: usize,
) -> Result<(), HttpError> {
    if length.is_some_and(|length| length > (limit - body.len()) as u64) {
        return Err(HttpError::BodyTooLarge);
    }
    let mut left = length;
    while left != Some(0) {
        let bytes = reader.fill_buf()?;
        if bytes.is_empty() {
            return left.map_or(Ok(()), |_| Err(HttpError::UnexpectedEof));
        }
        let count = left.map_or(bytes.len(), |left| {
            bytes.len().min(usize::try_from(left).unwrap_or(usize::MAX))
        });
        if count > limit - body.len() {
            return Err(HttpError::BodyTooLarge);
        }
        reserve(body, count, limit);
        body.extend_from_slice(&bytes[..count]);
        reader.consume(count);
        left = left.map(|left| left - count as u64);
    }
    Ok(())
}

/// This makes room for `extra` more bytes. The buffer doubles like a `Vec`, but never grows past
/// `limit`, so a body's allocation stays within its limit.
fn reserve(body: &mut Vec<u8>, extra: usize, limit: usize) {
    let needed = body.len() + extra;
    if needed > body.capacity() {
        let target = needed.max(body.capacity().saturating_mul(2)).min(limit);
        body.reserve_exact(target - body.len());
    }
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
