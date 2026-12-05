//! This module reads the lines of a response from a buffered stream, each within a byte budget.

use std::io::{self, BufRead, Read, Write};

use crate::HttpError;

/// This reads one line up to its LF, and gives the line without the LF. Each byte read comes off
/// `budget`, and the answer is `None` once the line runs past `budget`.
pub(crate) fn read_line<R: BufRead>(
    reader: &mut R,
    budget: &mut usize,
) -> Result<Option<Vec<u8>>, HttpError> {
    let mut line = Vec::new();
    loop {
        let bytes = reader.fill_buf()?;
        if bytes.is_empty() {
            return Err(HttpError::UnexpectedEof);
        }
        let end = bytes.iter().position(|&byte| byte == b'\n');
        let count = end.map_or(bytes.len(), |end| end + 1);
        if count > *budget {
            return Ok(None);
        }
        *budget -= count;
        line.extend_from_slice(&bytes[..count]);
        reader.consume(count);
        if end.is_some() {
            line.pop();
            return Ok(Some(line));
        }
    }
}

/// This drops the CR at the end of `line`, or gives `None` when the line has no CR to drop.
pub(crate) fn strip_cr(mut line: Vec<u8>) -> Option<Vec<u8>> {
    (line.pop() == Some(b'\r')).then_some(line)
}

/// This retries a read, write or flush that a signal interrupted, so the caller sees only real
/// failures.
pub(crate) struct Retry<S>(pub(crate) S);

impl<R: Read> Read for Retry<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        loop {
            match self.0.read(buf) {
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                result => return result,
            }
        }
    }
}

impl<W: Write> Write for Retry<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        loop {
            match self.0.write(buf) {
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                result => return result,
            }
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        loop {
            match self.0.flush() {
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                result => return result,
            }
        }
    }
}
