//! This fuzz target feeds arbitrary bytes as a server's response to a `GET` or a `HEAD` request
//! through `ofw_http::exchange` with default limits. The first input byte chooses the method, and
//! the rest is the response. It checks that parsing never panics, stops reading once its input
//! ends and keeps every accepted response within the limits.

#![no_main]
#![forbid(unsafe_code)]

use std::io::{self, Read, Write};

use libfuzzer_sys::fuzz_target;
use ofw_http::{exchange, HttpError, Limits, Request, Response};

/// This in-memory stream serves a fixed response slice, records how many bytes the client reads
/// and counts reads after the end of the slice.
struct ResponseStream<'a> {
    data: &'a [u8],
    read_pos: usize,
    eof_reads: usize,
    written: usize,
}

impl<'a> ResponseStream<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            read_pos: 0,
            eof_reads: 0,
            written: 0,
        }
    }
}

impl Read for ResponseStream<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        assert!(self.read_pos <= self.data.len());
        let remaining = &self.data[self.read_pos..];
        if remaining.is_empty() {
            self.eof_reads += 1;
            assert!(
                self.eof_reads <= 1,
                "ofw-http kept reading after the stream reached EOF"
            );
            return Ok(0);
        }
        let count = buf.len().min(remaining.len());
        buf[..count].copy_from_slice(&remaining[..count]);
        self.read_pos += count;
        Ok(count)
    }
}

impl Write for ResponseStream<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.written += buf.len();
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// `method` is `GET` for an even first byte and `HEAD` for an odd one, so the fuzzer reaches the
/// framing of a response that has no body.
fn method(choice: u8) -> &'static str {
    if choice.is_multiple_of(2) {
        "GET"
    } else {
        "HEAD"
    }
}

/// `check_response` checks that an accepted response stays within the limits and within the bytes
/// the client read.
fn check_response(response: &Response, method: &str, read: usize, limits: Limits) {
    assert!((200..=599).contains(&response.status));
    assert!(response.headers.len() <= 100);
    assert!(response.body.len() <= limits.max_body_bytes);
    assert!(response.body.len() <= read);
    assert!(response.body.capacity() <= limits.max_body_bytes);
    // A response to HEAD has no body, whatever its headers say.
    assert!(method != "HEAD" || response.body.is_empty());
}

/// `check_error` checks that an error comes from the response, not from the request or the
/// stream.
fn check_error(error: &HttpError, method: &str) {
    match error {
        HttpError::UnexpectedEof
        | HttpError::HeaderTooLarge
        | HttpError::BodyTooLarge
        | HttpError::BadStatusLine
        | HttpError::BadHeader
        | HttpError::ConflictingLength
        | HttpError::BadChunk => {}
        HttpError::InvalidRequest => panic!("exchange refused the fixed {method} request"),
        HttpError::Io(error) => {
            panic!("exchange returned an I/O error on an infallible stream: {error}")
        }
    }
}

fuzz_target!(|data: &[u8]| {
    let Some((&choice, data)) = data.split_first() else {
        return;
    };
    let request = Request::new(method(choice), "example.com", "/");
    let limits = Limits::default();
    let mut stream = ResponseStream::new(data);

    let result = exchange(&mut stream, &request, limits);
    assert!(stream.written > 0);
    assert!(stream.eof_reads <= 1);
    match result {
        Ok(response) => check_response(&response, request.method, stream.read_pos, limits),
        Err(error) => check_error(&error, request.method),
    }
});
