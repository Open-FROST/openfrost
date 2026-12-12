//! This module implements bounded newline-delimited framing with absolute per-call deadlines.

use std::io::{self, Read, Write};
use std::time::{Duration, Instant};

pub use crate::deadline_tcp::StreamTimeout;
use crate::deadline_tcp::{deadline_from_duration, is_timeout_kind, remaining_until};
use crate::ElectrumError;

/// Fixed 4 KiB read scratch buffer avoids dynamic growth before newline framing checks run.
const READ_CHUNK_BYTES: usize = 4096;

/// Caps each stream write chunk so large broadcasts re-evaluate deadlines between records.
const WRITE_CHUNK_BYTES: usize = 16 * 1024;

/// `LineStream` reads and writes newline-delimited JSON frames over a stream.
///
/// Incoming lines check `max_line_bytes` before appending so an oversized peer frame fails before
/// reading the tail. Outgoing lines are written in bounded chunks under the caller deadline.
/// Closing or poisoning drops the transport stream immediately so file descriptors do not linger.
pub struct LineStream<S> {
    stream: Option<S>,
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
            stream: Some(stream),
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
        self.closed || self.stream.is_none()
    }

    /// `close` poisons the stream closed, drops the underlying stream and releases buffers.
    pub fn close(&mut self) {
        self.closed = true;
        self.stream = None;
        self.buf_pos = 0;
        self.buf_len = 0;
        self.pending_line = Vec::new();
    }

    /// `get_ref` borrows the underlying transport stream while the stream remains open.
    pub fn get_ref(&self) -> Option<&S> {
        self.stream.as_ref()
    }

    /// `get_mut` mutably borrows the underlying transport stream while the stream remains open.
    pub fn get_mut(&mut self) -> Option<&mut S> {
        self.stream.as_mut()
    }

    /// Detaches the owned transport stream for bounded shutdown before closing.
    pub(crate) fn take_stream(&mut self) -> Option<S> {
        self.stream.take()
    }

    /// Reports whether an incomplete frame prefix already arrived before a new request.
    pub(crate) fn has_partial_line(&self) -> bool {
        !self.pending_line.is_empty()
    }
}

impl<S: Read + Write + StreamTimeout> LineStream<S> {
    /// `write_line_until` writes `line`, a trailing newline and flushes before `deadline`.
    pub fn write_line_until(
        &mut self,
        line: &[u8],
        deadline: Instant,
    ) -> Result<(), ElectrumError> {
        if self.is_closed() {
            return Err(ElectrumError::Closed);
        }
        if line.contains(&b'\n') || line.contains(&b'\r') {
            return self.fail(ElectrumError::Protocol);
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
        self.flush_until(deadline)?;
        self.clear_timeouts();
        if remaining_until(deadline).is_none() {
            return self.fail(ElectrumError::TimedOut);
        }
        Ok(())
    }

    /// `read_line_until` reads one complete line before `deadline`.
    pub fn read_line_until(&mut self, deadline: Instant) -> Result<Vec<u8>, ElectrumError> {
        self.read_line_inner(deadline, false)?
            .ok_or(ElectrumError::TimedOut)
    }

    /// `poll_line` waits up to `wait` for a line and returns `Ok(None)` on an idle timeout.
    pub fn poll_line(&mut self, wait: Duration) -> Result<Option<Vec<u8>>, ElectrumError> {
        self.read_line_inner(deadline_from_duration(wait), true)
    }

    /// Writes every byte in `bytes` in bounded chunks while updating both transport deadlines.
    fn write_all_until(
        &mut self,
        mut bytes: &[u8],
        deadline: Instant,
    ) -> Result<(), ElectrumError> {
        while !bytes.is_empty() {
            let chunk = &bytes[..bytes.len().min(WRITE_CHUNK_BYTES)];
            let res = self.arm_until(deadline)?.write(chunk);
            match res {
                Ok(0) => return self.fail(ElectrumError::Closed),
                Ok(written) => bytes = &bytes[written..],
                Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
                Err(err) => return self.fail(ElectrumError::from_io(err)),
            }
        }
        Ok(())
    }

    /// Flushes buffered writes while updating both transport deadlines from `deadline`.
    fn flush_until(&mut self, deadline: Instant) -> Result<(), ElectrumError> {
        loop {
            match self.arm_until(deadline)?.flush() {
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
        if self.is_closed() {
            return Err(ElectrumError::Closed);
        }
        loop {
            if let Some(line) = self.drain_buffered()? {
                self.clear_timeouts();
                if !allow_idle_timeout && remaining_until(deadline).is_none() {
                    return self.fail(ElectrumError::TimedOut);
                }
                return Ok(Some(line));
            }
            if !self.refill_buffer(deadline, allow_idle_timeout)? {
                self.clear_timeouts();
                return Ok(None);
            }
        }
    }

    /// Reads one chunk into `read_buf` with both read and write deadlines armed for TLS reads.
    fn refill_buffer(
        &mut self,
        deadline: Instant,
        allow_idle_timeout: bool,
    ) -> Result<bool, ElectrumError> {
        loop {
            let Some(remaining) = remaining_until(deadline) else {
                return self.handle_read_timeout(allow_idle_timeout);
            };
            self.arm_timeouts(remaining)?;
            let Some(stream) = self.stream.as_mut() else {
                return Err(ElectrumError::Closed);
            };
            match stream.read(&mut self.read_buf) {
                Ok(0) => return self.fail(ElectrumError::Closed),
                Ok(count) => {
                    self.buf_pos = 0;
                    self.buf_len = count;
                    return Ok(true);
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
    pub(crate) fn drain_buffered(&mut self) -> Result<Option<Vec<u8>>, ElectrumError> {
        if self.is_closed() {
            return Err(ElectrumError::Closed);
        }
        if self.buf_pos >= self.buf_len {
            return Ok(None);
        }
        let (start, end) = (self.buf_pos, self.buf_len);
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
        (self.buf_pos, self.buf_len) = (0, 0);
        Ok(None)
    }

    /// Returns `Ok(false)` for idle poll timeouts and poisons the stream on mid-line timeouts.
    fn handle_read_timeout(&mut self, allow_idle_timeout: bool) -> Result<bool, ElectrumError> {
        if allow_idle_timeout && self.pending_line.is_empty() {
            return Ok(false);
        }
        self.fail(ElectrumError::TimedOut)
    }

    /// Arms both transport timeouts from `deadline` or poisons with `TimedOut` once elapsed.
    fn arm_until(&mut self, deadline: Instant) -> Result<&mut S, ElectrumError> {
        let Some(remaining) = remaining_until(deadline) else {
            return self.fail(ElectrumError::TimedOut);
        };
        self.arm_timeouts(remaining)?;
        self.stream.as_mut().ok_or(ElectrumError::Closed)
    }

    /// Arms both read and write timeouts so TLS operations cannot block in either direction.
    fn arm_timeouts(&mut self, timeout: Duration) -> Result<(), ElectrumError> {
        let Some(stream) = self.stream.as_mut() else {
            return Err(ElectrumError::Closed);
        };
        let res = stream
            .set_read_timeout(Some(timeout))
            .and_then(|()| stream.set_write_timeout(Some(timeout)));
        res.map_err(|err| {
            self.close();
            ElectrumError::from_io(err)
        })
    }

    /// Clears both read and write timeouts on the underlying stream if still attached.
    fn clear_timeouts(&mut self) {
        if let Some(stream) = self.stream.as_mut() {
            let _ = stream.set_read_timeout(None);
            let _ = stream.set_write_timeout(None);
        }
    }

    /// Poisons the stream and returns `Err(error)`.
    fn fail<T>(&mut self, error: ElectrumError) -> Result<T, ElectrumError> {
        self.close();
        Err(error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn close_releases_pending_line_capacity_and_stream() {
        let mut wire = LineStream::new((), 1024);
        wire.pending_line.extend_from_slice(&[b'x'; 512]);
        assert!(wire.pending_line.capacity() >= 512);
        wire.close();
        assert_eq!(wire.pending_line.capacity(), 0);
        assert!(wire.get_ref().is_none());
        assert!(wire.is_closed());
    }
}
