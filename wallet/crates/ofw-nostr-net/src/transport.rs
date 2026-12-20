//! Reapply one absolute deadline before each socket operation, including
//! writes that the WebSocket reader makes in response to control frames.
use ofw_tls::TlsStream;
use std::{
    cell::Cell,
    io::{self, Read, Write},
    net::{SocketAddr, TcpStream},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

// Limit each write to one TLS record so partial progress cannot prolong
// a large socket write indefinitely.
const WRITE_CHUNK: usize = 16 * 1024;
const STOP_POLL: Duration = Duration::from_millis(50);
pub(crate) type Stop = Arc<AtomicBool>;

pub(crate) fn remaining(deadline: Instant) -> io::Result<Duration> {
    deadline
        .checked_duration_since(Instant::now())
        .filter(|t| !t.is_zero())
        .ok_or_else(|| io::ErrorKind::WouldBlock.into())
}

pub(crate) struct Tcp {
    socket: TcpStream,
    deadline: Cell<Instant>,
    idle: Cell<Option<Instant>>,
    stop: Option<Stop>,
    closing: Cell<bool>,
}

impl Tcp {
    pub(crate) fn open(
        addr: SocketAddr,
        deadline: Instant,
        stop: Option<Stop>,
    ) -> io::Result<Self> {
        let socket = TcpStream::connect_timeout(&addr, remaining(deadline)?)?;
        socket.set_nodelay(true)?;
        Ok(Self {
            socket,
            deadline: Cell::new(deadline),
            idle: Cell::new(None),
            stop,
            closing: Cell::new(false),
        })
    }

    // Slice worker waits so a stop can interrupt a stalled TLS record.
    // Retry here, before a short wait can reach the framing layers.
    fn attempt<T>(
        &self,
        mut op: impl FnMut(&TcpStream, Duration) -> io::Result<T>,
    ) -> io::Result<T> {
        let idle = self.idle.get();
        let end = idle.unwrap_or(self.deadline.get());
        loop {
            let mut wait = remaining(end)?;
            if let Some(stop) = &self.stop {
                if idle.is_none() && !self.closing.get() && stop.load(Ordering::Acquire) {
                    return Err(io::ErrorKind::ConnectionAborted.into());
                }
                wait = wait.min(STOP_POLL);
            }
            match op(&self.socket, wait) {
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                    ) =>
                {
                    continue
                }
                result => return result,
            }
        }
    }
}

impl Read for Tcp {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.attempt(|mut socket, wait| {
            socket.set_read_timeout(Some(wait))?;
            socket.read(buf)
        })?;
        // An incomplete record must finish within the original deadline.
        self.idle.set(None);
        Ok(n)
    }
}

impl Write for Tcp {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.attempt(|mut socket, wait| {
            socket.set_write_timeout(Some(wait))?;
            socket.write(&buf[..buf.len().min(WRITE_CHUNK)])
        })
    }

    fn flush(&mut self) -> io::Result<()> {
        self.attempt(|mut socket, wait| {
            socket.set_write_timeout(Some(wait))?;
            socket.flush()
        })?;
        remaining(self.deadline.get()).map(|_| ())
    }
}

pub(crate) struct Wire(pub(crate) TlsStream<Tcp>);

impl Wire {
    pub(crate) fn until(&self, deadline: Instant) {
        self.0.get_ref().deadline.set(deadline);
    }

    pub(crate) fn poll_until(&self, idle: Instant) {
        self.0.get_ref().idle.set(Some(idle));
    }

    pub(crate) fn was_idle(&self) -> bool {
        self.0.get_ref().idle.take().is_some()
    }

    pub(crate) fn closing(&self) {
        self.0.get_ref().closing.set(true);
    }
}

impl Drop for Wire {
    fn drop(&mut self) {
        // TLS can write on drop. Only an explicit close grants a shutdown budget.
        // In particular, an expired queued send never enters Connection::send.
        let tcp = self.0.get_ref();
        tcp.idle.set(None);
        if !tcp.closing.get() {
            tcp.deadline.set(Instant::now());
        }
    }
}

impl Read for Wire {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        remaining(self.0.get_ref().deadline.get())?;
        let n = self.0.read(buf)?;
        // TLS may have buffered these bytes during an earlier read.
        self.0.get_ref().idle.set(None);
        Ok(n)
    }
}

impl Write for Wire {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        remaining(self.0.get_ref().deadline.get())?;
        self.0.write(buf)
    }
    fn flush(&mut self) -> io::Result<()> {
        remaining(self.0.get_ref().deadline.get())?;
        self.0.flush()
    }
}
