//! This module implements bounded newline-delimited framing with absolute per-call deadlines.

use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use ofw_tls::TlsStream;

use crate::ElectrumError;

/// Fixed 4 KiB read scratch buffer avoids dynamic growth before newline framing checks run.
const READ_CHUNK_BYTES: usize = 4096;

/// `StreamTimeout` updates blocking read and write timeouts on an Electrum transport stream.
pub trait StreamTimeout {
    /// Sets the timeout for subsequent read calls.
    fn set_read_timeout(&mut self, timeout: Option<Duration>) -> io::Result<()>;

    /// Sets the timeout for subsequent write calls.
    fn set_write_timeout(&mut self, timeout: Option<Duration>) -> io::Result<()>;
}

impl StreamTimeout for TcpStream {
    fn set_read_timeout(&mut self, timeout: Option<Duration>) -> io::Result<()> {
        TcpStream::set_read_timeout(self, timeout)
    }

    fn set_write_timeout(&mut self, timeout: Option<Duration>) -> io::Result<()> {
        TcpStream::set_write_timeout(self, timeout)
    }
}

impl StreamTimeout for TlsStream<TcpStream> {
    fn set_read_timeout(&mut self, timeout: Option<Duration>) -> io::Result<()> {
        self.get_mut().set_read_timeout(timeout)
    }

    fn set_write_timeout(&mut self, timeout: Option<Duration>) -> io::Result<()> {
        self.get_mut().set_write_timeout(timeout)
    }
}

/// `LineStream` reads and writes bounded newline-delimited JSON frames over a stream.
///
/// Incoming bytes are checked against `max_line_bytes` before appending to the line buffer so an
/// oversized peer line fails without growing memory past the limit. A mid-line timeout or protocol
/// error marks the stream closed so framing never loses synchronization.
pub struct LineStream<S> {
    stream: S,
    read_buf: [u8; READ_CHUNK_BYTES],
    buf_pos: usize,
    buf_len: usize,
    pending_line: Vec<u8>,
    max_line_bytes: usize,
    closed: bool,
}

impl<S> LineStream<S> {
    /// `new` wraps `stream` with a per-line byte ceiling of `max_line_bytes`.
    pub fn new(stream: S, max_line_bytes: usize) -> Self {
        Self {
            stream,
            read_buf: [0u8; READ_CHUNK_BYTES],
            buf_pos: 0,
            buf_len: 0,
            pending_line: Vec::new(),
            max_line_bytes,
            closed: false,
        }
    }

    /// `is_closed` reports whether this stream has been poisoned or ended.
    pub fn is_closed(&self) -> bool {
        self.closed
    }

    /// `close` poisons the stream closed and drops any buffered bytes.
    pub fn close(&mut self) {
        self.closed = true;
        self.buf_pos = 0;
        self.buf_len = 0;
        self.pending_line.clear();
    }

    /// `get_ref` borrows the underlying transport stream.
    pub fn get_ref(&self) -> &S {
        &self.stream
    }

    /// `get_mut` mutably borrows the underlying transport stream.
    #[allow(dead_code)]
    pub fn get_mut(&mut self) -> &mut S {
        &mut self.stream
    }
}

impl<S: Read + Write + StreamTimeout> LineStream<S> {
    /// `write_line_until` writes `line`, a trailing newline and flushes before `deadline`.
    pub fn write_line_until(
        &mut self,
        line: &[u8],
        deadline: Instant,
    ) -> Result<(), ElectrumError> {
        if self.closed {
            return Err(ElectrumError::Closed);
        }
        if line.contains(&b'\n') || line.contains(&b'\r') {
            self.close();
            return Err(ElectrumError::Protocol);
        }
        if line.len() < READ_CHUNK_BYTES {
            let mut framed = [0u8; READ_CHUNK_BYTES];
            framed[..line.len()].copy_from_slice(line);
            framed[line.len()] = b'\n';
            self.write_all_until(&framed[..=line.len()], deadline)?;
        } else {
            self.write_all_until(line, deadline)?;
            self.write_all_until(b"\n", deadline)?;
        }
        self.flush_until(deadline)
    }

    /// `read_line_until` reads one complete line before `deadline`.
    pub fn read_line_until(&mut self, deadline: Instant) -> Result<Vec<u8>, ElectrumError> {
        match self.read_line_inner(deadline, false)? {
            Some(line) => Ok(line),
            None => Err(ElectrumError::TimedOut),
        }
    }

    /// `poll_line` waits up to `wait` for a line and returns `Ok(None)` on an idle timeout.
    pub fn poll_line(&mut self, wait: Duration) -> Result<Option<Vec<u8>>, ElectrumError> {
        let deadline = deadline_from_duration(wait);
        self.read_line_inner(deadline, true)
    }

    /// Writes every byte in `bytes` while updating socket write timeouts from `deadline`.
    fn write_all_until(
        &mut self,
        mut bytes: &[u8],
        deadline: Instant,
    ) -> Result<(), ElectrumError> {
        while !bytes.is_empty() {
            let remaining = self.require_remaining(deadline)?;
            self.set_write_timeout(remaining)?;
            match self.stream.write(bytes) {
                Ok(0) => return self.fail(ElectrumError::Closed),
                Ok(written) => bytes = &bytes[written..],
                Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
                Err(err) => return self.fail(ElectrumError::from_io(err)),
            }
        }
        Ok(())
    }

    /// Flushes buffered writes while updating the socket write timeout from `deadline`.
    fn flush_until(&mut self, deadline: Instant) -> Result<(), ElectrumError> {
        loop {
            let remaining = self.require_remaining(deadline)?;
            self.set_write_timeout(remaining)?;
            match self.stream.flush() {
                Ok(()) => return Ok(()),
                Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
                Err(err) => return self.fail(ElectrumError::from_io(err)),
            }
        }
    }

    /// Reads until one newline-delimited line finishes, or returns `Ok(None)` when idle.
    fn read_line_inner(
        &mut self,
        deadline: Instant,
        allow_idle_timeout: bool,
    ) -> Result<Option<Vec<u8>>, ElectrumError> {
        if self.closed {
            return Err(ElectrumError::Closed);
        }
        loop {
            if let Some(line) = self.drain_buffered()? {
                return Ok(Some(line));
            }
            let Some(remaining) = remaining_until(deadline) else {
                return self.handle_read_timeout(allow_idle_timeout);
            };
            self.set_read_timeout(remaining)?;
            match self.stream.read(&mut self.read_buf) {
                Ok(0) => return self.fail(ElectrumError::Closed),
                Ok(count) => {
                    self.buf_pos = 0;
                    self.buf_len = count;
                }
                Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
                Err(err) if is_timeout_kind(err.kind()) => {
                    return self.handle_read_timeout(allow_idle_timeout);
                }
                Err(err) => return self.fail(ElectrumError::from_io(err)),
            }
        }
    }

    /// Scans buffered bytes for `\n`, checking `max_line_bytes` before growing `pending_line`.
    fn drain_buffered(&mut self) -> Result<Option<Vec<u8>>, ElectrumError> {
        if self.buf_pos >= self.buf_len {
            return Ok(None);
        }
        let start = self.buf_pos;
        let end = self.buf_len;
        let room = self.max_line_bytes.saturating_sub(self.pending_line.len());
        if let Some(nl) = self.read_buf[start..end].iter().position(|&b| b == b'\n') {
            if nl > room {
                return self.fail(ElectrumError::FrameTooLarge);
            }
            self.pending_line
                .extend_from_slice(&self.read_buf[start..start + nl]);
            self.buf_pos = start + nl + 1;
            let mut line = std::mem::take(&mut self.pending_line);
            if line.last() == Some(&b'\r') {
                line.pop();
            }
            return Ok(Some(line));
        }
        if end - start > room {
            return self.fail(ElectrumError::FrameTooLarge);
        }
        self.pending_line
            .extend_from_slice(&self.read_buf[start..end]);
        self.buf_pos = 0;
        self.buf_len = 0;
        Ok(None)
    }

    /// Returns `Ok(None)` for idle poll timeouts and poisons the stream on mid-line timeouts.
    fn handle_read_timeout(
        &mut self,
        allow_idle_timeout: bool,
    ) -> Result<Option<Vec<u8>>, ElectrumError> {
        if allow_idle_timeout && self.pending_line.is_empty() {
            return Ok(None);
        }
        self.fail(ElectrumError::TimedOut)
    }

    /// Computes a non-zero remaining budget or poisons the stream with `TimedOut`.
    fn require_remaining(&mut self, deadline: Instant) -> Result<Duration, ElectrumError> {
        match remaining_until(deadline) {
            Some(remaining) => Ok(remaining),
            None => self.fail(ElectrumError::TimedOut),
        }
    }

    /// Updates the read timeout or poisons the stream on transport failure.
    fn set_read_timeout(&mut self, timeout: Duration) -> Result<(), ElectrumError> {
        self.stream
            .set_read_timeout(Some(timeout))
            .map_err(|err| self.poison_with(ElectrumError::from_io(err)))
    }

    /// Updates the write timeout or poisons the stream on transport failure.
    fn set_write_timeout(&mut self, timeout: Duration) -> Result<(), ElectrumError> {
        self.stream
            .set_write_timeout(Some(timeout))
            .map_err(|err| self.poison_with(ElectrumError::from_io(err)))
    }

    /// Poisons the stream and returns `Err(error)`.
    fn fail<T>(&mut self, error: ElectrumError) -> Result<T, ElectrumError> {
        Err(self.poison_with(error))
    }

    /// Poisons the stream and returns `error`.
    fn poison_with(&mut self, error: ElectrumError) -> ElectrumError {
        self.close();
        error
    }
}

/// Computes `Instant::now() + duration` without panicking on overflow.
pub(crate) fn deadline_from_duration(duration: Duration) -> Instant {
    let now = Instant::now();
    now.checked_add(duration).unwrap_or(now)
}

/// Returns the non-zero time remaining until `deadline`, or `None` once elapsed.
fn remaining_until(deadline: Instant) -> Option<Duration> {
    deadline
        .checked_duration_since(Instant::now())
        .filter(|remaining| !remaining.is_zero())
}

/// Reports whether an I/O error kind denotes a socket timeout on Unix or macOS.
fn is_timeout_kind(kind: io::ErrorKind) -> bool {
    matches!(kind, io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock)
}
