//! This module wraps `TcpStream` with aggregate read and write wall-clock deadlines.

use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use ofw_tls::TlsStream;

/// Caps each blocking TCP write syscall so macOS `SO_SNDTIMEO` cannot reset indefinitely on
/// slow-trickle large writes.
const MAX_WRITE_CHUNK_BYTES: usize = 16 * 1024;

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

impl StreamTimeout for TlsStream<DeadlineTcp> {
    fn set_read_timeout(&mut self, timeout: Option<Duration>) -> io::Result<()> {
        self.get_mut().set_read_timeout(timeout)
    }

    fn set_write_timeout(&mut self, timeout: Option<Duration>) -> io::Result<()> {
        self.get_mut().set_write_timeout(timeout)
    }
}

/// `DeadlineTcp` wraps a `TcpStream` and enforces one aggregate wall-clock deadline per window.
///
/// Every `read`, `write` and `flush` call updates the socket timeout to the time left until the
/// active deadline. A slow-trickle peer therefore cannot reset per-syscall timers forever.
///
/// Deadlines expire with [`io::ErrorKind::WouldBlock`] to match Unix socket timeout semantics so
/// `ofw-tls` treats idle read timeouts as resumable `errSSLWouldBlock` rather than fatal I/O.
pub struct DeadlineTcp {
    tcp: TcpStream,
    read_deadline: Option<Instant>,
    write_deadline: Option<Instant>,
}

impl DeadlineTcp {
    /// `new` wraps a connected `TcpStream` with no active deadlines.
    pub fn new(tcp: TcpStream) -> Self {
        Self {
            tcp,
            read_deadline: None,
            write_deadline: None,
        }
    }

    /// `get_ref` borrows the underlying `TcpStream`.
    pub fn get_ref(&self) -> &TcpStream {
        &self.tcp
    }

    /// Updates the socket timeout from `deadline` or returns `WouldBlock` once expired.
    fn apply_deadline(&self, deadline: Option<Instant>, is_read: bool) -> io::Result<()> {
        let Some(limit) = deadline else {
            return Ok(());
        };
        let remaining = limit
            .checked_duration_since(Instant::now())
            .filter(|dur| !dur.is_zero())
            .ok_or_else(|| io::Error::from(io::ErrorKind::WouldBlock))?;
        if is_read {
            self.tcp.set_read_timeout(Some(remaining))
        } else {
            self.tcp.set_write_timeout(Some(remaining))
        }
    }
}

impl Read for DeadlineTcp {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.apply_deadline(self.read_deadline, true)?;
        self.tcp.read(buf).map_err(as_would_block_on_timeout)
    }
}

impl Write for DeadlineTcp {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.apply_deadline(self.write_deadline, false)?;
        let slice = if self.write_deadline.is_some() && buf.len() > MAX_WRITE_CHUNK_BYTES {
            &buf[..MAX_WRITE_CHUNK_BYTES]
        } else {
            buf
        };
        self.tcp.write(slice).map_err(as_would_block_on_timeout)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.apply_deadline(self.write_deadline, false)?;
        self.tcp.flush().map_err(as_would_block_on_timeout)?;
        if let Some(limit) = self.write_deadline {
            if remaining_until(limit).is_none() {
                return Err(io::Error::from(io::ErrorKind::WouldBlock));
            }
        }
        Ok(())
    }
}

impl StreamTimeout for DeadlineTcp {
    fn set_read_timeout(&mut self, timeout: Option<Duration>) -> io::Result<()> {
        self.read_deadline = deadline_for_timeout(timeout)?;
        if timeout.is_none() {
            self.tcp.set_read_timeout(None)?;
        }
        Ok(())
    }

    fn set_write_timeout(&mut self, timeout: Option<Duration>) -> io::Result<()> {
        self.write_deadline = deadline_for_timeout(timeout)?;
        if timeout.is_none() {
            self.tcp.set_write_timeout(None)?;
        }
        Ok(())
    }
}

/// Converts an optional timeout into an absolute deadline, refusing zero or overflowing values.
fn deadline_for_timeout(timeout: Option<Duration>) -> io::Result<Option<Instant>> {
    let Some(dur) = timeout else {
        return Ok(None);
    };
    if dur.is_zero() {
        return Err(io::Error::from(io::ErrorKind::WouldBlock));
    }
    let deadline = Instant::now()
        .checked_add(dur)
        .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
    Ok(Some(deadline))
}

/// Keeps socket read and write timeouts in `WouldBlock` form for resumable TLS polls.
fn as_would_block_on_timeout(error: io::Error) -> io::Error {
    if error.kind() == io::ErrorKind::TimedOut {
        return io::Error::from(io::ErrorKind::WouldBlock);
    }
    error
}

/// Computes `Instant::now() + duration` without panicking on overflow.
pub(crate) fn deadline_from_duration(duration: Duration) -> Instant {
    let now = Instant::now();
    now.checked_add(duration).unwrap_or(now)
}

/// Returns the non-zero time remaining until `deadline`, or `None` once elapsed.
pub(crate) fn remaining_until(deadline: Instant) -> Option<Duration> {
    deadline
        .checked_duration_since(Instant::now())
        .filter(|remaining| !remaining.is_zero())
}

/// Reports whether an I/O error kind denotes a socket timeout on Unix or macOS.
pub(crate) fn is_timeout_kind(kind: io::ErrorKind) -> bool {
    matches!(kind, io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock)
}
