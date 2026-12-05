//! This module reads a response's body, by its length, by its chunks or up to the end of the
//! stream.

use std::io::BufRead;

use crate::field::is_field_value;
use crate::line::{read_line, strip_cr};
use crate::response::read_fields;
use crate::HttpError;

/// A chunk-size line holds the size in hex and any extensions, which the client ignores. A longer
/// line fails as a bad chunk.
const MAX_CHUNK_LINE: usize = 4096;

/// This ends each chunk's data.
const CRLF: [u8; 2] = *b"\r\n";

/// This is the shortest final chunk-size line (`0\r\n`).
const LAST_CHUNK_MIN: usize = b"0\r\n".len();

/// This reads a chunked body (RFC 9112 section 7.1) onto `body`. Every byte of the chunks counts
/// toward `max_body`, size lines and line ends included, so a server can't pad the body with tiny
/// chunks or long extensions. Extensions are ignored. The trailers count toward the header budget
/// and are dropped.
pub(crate) fn read_chunked<R: BufRead>(
    reader: &mut R,
    body: &mut Vec<u8>,
    header_budget: &mut usize,
    max_body: usize,
) -> Result<(), HttpError> {
    if max_body < LAST_CHUNK_MIN {
        return Err(HttpError::BodyTooLarge);
    }
    // This is how many more bytes the chunks may take. The body's length plus `room` never passes
    // `max_body`.
    let mut room = max_body;
    loop {
        let size = read_chunk_size(reader, &mut room)?;
        if size == 0 {
            read_fields(reader, header_budget)?;
            return Ok(());
        }
        // Each data chunk also needs its trailing CRLF and a final `0\r\n` line.
        spend(&mut room, CRLF.len())?;
        let data_room = room
            .checked_sub(LAST_CHUNK_MIN)
            .ok_or(HttpError::BodyTooLarge)?;
        let start = body.len();
        read_body(reader, body, Some(size), start + data_room)?;
        spend(&mut room, body.len() - start)?;
        let mut end = [0; CRLF.len()];
        reader.read_exact(&mut end)?;
        if end != CRLF {
            return Err(HttpError::BadChunk);
        }
    }
}

/// This reads a chunk-size line such as `1a;name=value` and gives the size. The line's bytes come
/// off `room`, and the read stops at the smaller of `room` and 4096 bytes.
fn read_chunk_size<R: BufRead>(reader: &mut R, room: &mut usize) -> Result<u64, HttpError> {
    let limit = (*room).min(MAX_CHUNK_LINE);
    let mut budget = limit;
    let over = if *room <= MAX_CHUNK_LINE {
        HttpError::BodyTooLarge
    } else {
        HttpError::BadChunk
    };
    let line = read_line(reader, &mut budget)?.ok_or(over)?;
    *room -= limit - budget;
    let line = strip_cr(line).ok_or(HttpError::BadChunk)?;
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

/// This takes `count` bytes off a chunked body's `room`, or fails when the room is too small.
fn spend(room: &mut usize, count: usize) -> Result<(), HttpError> {
    *room = room.checked_sub(count).ok_or(HttpError::BodyTooLarge)?;
    Ok(())
}

/// This moves `length` bytes from `reader` onto the end of `body`, or every byte up to the end of
/// the stream when `length` is `None`. A body longer than `limit` fails before the extra bytes
/// are kept, and a known length over `limit` fails before any byte is read.
pub(crate) fn read_body<R: BufRead>(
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
        reserve(body, count, limit)?;
        body.extend_from_slice(&bytes[..count]);
        reader.consume(count);
        left = left.map(|left| left - count as u64);
    }
    Ok(())
}

/// This makes room for `extra` more bytes. The buffer doubles like a `Vec`, but never grows past
/// `limit`, so a body's allocation stays within its limit. A body the system can't allocate
/// counts as too large, so a huge limit can't make the client abort.
fn reserve(body: &mut Vec<u8>, extra: usize, limit: usize) -> Result<(), HttpError> {
    let needed = body.len() + extra;
    if needed > body.capacity() {
        let target = needed.max(body.capacity().saturating_mul(2)).min(limit);
        body.try_reserve_exact(target - body.len())
            .map_err(|_| HttpError::BodyTooLarge)?;
    }
    Ok(())
}
