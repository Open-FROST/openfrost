//! Reapply one absolute deadline before each socket operation, including
//! writes that the WebSocket reader makes in response to control frames.
use ofw_tls::TlsStream;
use std::{
    cell::Cell,
    io::{self, Read, Write},
    net::{SocketAddr, TcpStream},
    time::{Duration, Instant},
};

// Limit each write to one TLS record so partial progress cannot prolong
// a large socket write indefinitely.
const WRITE_CHUNK: usize = 16 * 1024;

pub(crate) fn remaining(deadline: Instant) -> io::Result<Duration> {
    deadline
        .checked_duration_since(Instant::now())
        .filter(|t| !t.is_zero())
        .ok_or_else(|| io::ErrorKind::WouldBlock.into())
}

pub(crate) struct Tcp {
    socket: TcpStream,
    deadline: Cell<Instant>,
}

impl Tcp {
    pub(crate) fn open(addr: SocketAddr, deadline: Instant) -> io::Result<Self> {
        let socket = TcpStream::connect_timeout(&addr, remaining(deadline)?)?;
        socket.set_nodelay(true)?;
        Ok(Self {
            socket,
            deadline: Cell::new(deadline),
        })
    }

    fn budget(&self) -> io::Result<Duration> {
        remaining(self.deadline.get())
    }
}

impl Read for Tcp {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.socket.set_read_timeout(Some(self.budget()?))?;
        self.socket.read(buf).map_err(timeout)
    }
}

impl Write for Tcp {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.socket.set_write_timeout(Some(self.budget()?))?;
        self.socket
            .write(&buf[..buf.len().min(WRITE_CHUNK)])
            .map_err(timeout)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.socket.set_write_timeout(Some(self.budget()?))?;
        self.socket.flush().map_err(timeout)?;
        self.budget().map(|_| ())
    }
}

fn timeout(e: io::Error) -> io::Error {
    if e.kind() == io::ErrorKind::TimedOut {
        io::ErrorKind::WouldBlock.into()
    } else {
        e
    }
}

/// Check the same deadline when TLS already holds buffered plaintext.
pub(crate) struct Wire(pub(crate) TlsStream<Tcp>);

impl Wire {
    pub(crate) fn until(&self, deadline: Instant) {
        self.0.get_ref().deadline.set(deadline);
    }
}

impl Read for Wire {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.get_ref().budget()?;
        self.0.read(buf)
    }
}

impl Write for Wire {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.get_ref().budget()?;
        self.0.write(buf)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.0.get_ref().budget()?;
        self.0.flush()
    }
}
