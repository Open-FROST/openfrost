//! This module defines transport connectors and aggregate wall-clock deadlines for TCP streams.

use std::io::{self, ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::{Duration, Instant};

use ofw_http::HttpError;

use crate::CoreRpcError;

/// This opens a blocking stream for one HTTP JSON-RPC exchange.
pub trait Connector {
    /// This is the blocking stream passed to `ofw_http::exchange`.
    type Stream: Read + Write;

    /// `connect` opens one fresh stream to the Bitcoin Core endpoint.
    ///
    /// # Errors
    ///
    /// Connection or timeout failures return [`CoreRpcError::Http`].
    fn connect(&mut self) -> Result<Self::Stream, CoreRpcError>;
}

/// This wraps a [`TcpStream`] and enforces one absolute wall-clock deadline across every I/O call.
///
/// Before each `read`, `write`, and `flush`, the stream shrinks the socket timeout to the time left
/// until `deadline`. A slow peer that trickles bytes therefore fails with [`ErrorKind::TimedOut`]
/// once the deadline expires.
#[derive(Debug)]
pub struct DeadlineStream {
    stream: TcpStream,
    deadline: Instant,
}

impl DeadlineStream {
    /// `new` binds `stream` to the absolute `deadline`.
    pub fn new(stream: TcpStream, deadline: Instant) -> Self {
        Self { stream, deadline }
    }

    /// This gives the positive duration remaining before `deadline`, or [`ErrorKind::TimedOut`].
    fn remaining(&self) -> io::Result<Duration> {
        self.deadline
            .checked_duration_since(Instant::now())
            .filter(|left| !left.is_zero())
            .ok_or_else(|| io::Error::from(ErrorKind::TimedOut))
    }
}

impl Read for DeadlineStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        loop {
            let left = self.remaining()?;
            self.stream.set_read_timeout(Some(left))?;
            match self.stream.read(buf) {
                Err(error) if is_timeout_error(&error) => continue,
                outcome => return outcome,
            }
        }
    }
}

impl Write for DeadlineStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        loop {
            let left = self.remaining()?;
            self.stream.set_write_timeout(Some(left))?;
            match self.stream.write(buf) {
                Err(error) if is_timeout_error(&error) => continue,
                outcome => return outcome,
            }
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        loop {
            let left = self.remaining()?;
            self.stream.set_write_timeout(Some(left))?;
            match self.stream.flush() {
                Err(error) if is_timeout_error(&error) => continue,
                outcome => return outcome,
            }
        }
    }
}

/// This connects to a Bitcoin Core RPC socket over plain TCP with an aggregate exchange deadline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TcpConnector {
    addr: SocketAddr,
    connect_timeout: Duration,
    io_timeout: Duration,
}

impl TcpConnector {
    /// `new` builds a TCP connector with non-zero connect and total exchange timeouts.
    ///
    /// # Errors
    ///
    /// Zero timeouts return [`CoreRpcError::InvalidTarget`].
    pub fn new(
        addr: SocketAddr,
        connect_timeout: Duration,
        io_timeout: Duration,
    ) -> Result<Self, CoreRpcError> {
        if connect_timeout.is_zero() || io_timeout.is_zero() {
            return Err(CoreRpcError::InvalidTarget);
        }
        Ok(Self {
            addr,
            connect_timeout,
            io_timeout,
        })
    }
}

impl Connector for TcpConnector {
    type Stream = DeadlineStream;

    fn connect(&mut self) -> Result<Self::Stream, CoreRpcError> {
        let stream = TcpStream::connect_timeout(&self.addr, self.connect_timeout)
            .map_err(HttpError::from)?;
        stream.set_nodelay(true).map_err(HttpError::from)?;
        let deadline = Instant::now()
            .checked_add(self.io_timeout)
            .ok_or(CoreRpcError::InvalidTarget)?;
        Ok(DeadlineStream::new(stream, deadline))
    }
}

/// This identifies socket timeout errors on macOS and Linux blocking sockets.
fn is_timeout_error(error: &io::Error) -> bool {
    matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut)
}
