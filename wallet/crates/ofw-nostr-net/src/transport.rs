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
// A zero timeval disables socket timeouts.
const MIN_SOCKET_WAIT: Duration = Duration::from_micros(1);
const STOP_POLL: Duration = Duration::from_millis(50);
pub(crate) type Stop = Arc<AtomicBool>;

pub(crate) fn remaining(deadline: Instant) -> io::Result<Duration> {
    deadline
        .checked_duration_since(Instant::now())
        .filter(|t| !t.is_zero())
        .ok_or_else(|| io::ErrorKind::WouldBlock.into())
}

pub(crate) mod progress;
use progress::ReadProgress;

pub(crate) struct Tcp<W> {
    timer: W,
    socket: TcpStream,
    deadline: Cell<Instant>,
    progress: ReadProgress,
    stop: Option<Stop>,
    closing: Cell<bool>,
}

impl<W> Tcp<W> {
    pub(crate) fn open(
        addr: SocketAddr,
        deadline: Instant,
        stop: Option<Stop>,
        timer: W,
    ) -> io::Result<Self> {
        if stop
            .as_ref()
            .is_some_and(|flag| flag.load(Ordering::Acquire))
        {
            return Err(io::ErrorKind::ConnectionAborted.into());
        }
        let socket = TcpStream::connect_timeout(&addr, remaining(deadline)?)?;
        socket.set_nodelay(true)?;
        Ok(Self {
            timer,
            socket,
            deadline: Cell::new(deadline),
            progress: ReadProgress::default(),
            stop,
            closing: Cell::new(false),
        })
    }

    // Look for ready input between commands without parking the worker.
    // Restore blocking mode before the rest of the record or a control reply.
    fn try_read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        remaining(self.deadline.get())?;
        self.socket.set_nonblocking(true)?;
        let result = self.socket.read(buf);
        self.socket.set_nonblocking(false)?;
        result
    }
}

pub(crate) trait IoTimer {
    fn wait(&self) -> io::Result<Duration>;
}

impl IoTimer for () {
    fn wait(&self) -> io::Result<Duration> {
        Ok(Duration::MAX)
    }
}

// Retry here, before a short wait can reach the framing layers.
pub(crate) fn attempt<T>(
    end: Instant,
    stop: Option<&Stop>,
    interrupt: bool,
    timer: &impl IoTimer,
    mut op: impl FnMut(Duration) -> io::Result<T>,
) -> io::Result<T> {
    // Implicit TLS shutdown enters with an expired deadline. It must
    // not drive session timers as a side effect of dropping the stream.
    remaining(end)?;
    loop {
        let slice = timer.wait()?;
        let mut wait = remaining(end)?.min(slice);
        if let Some(stop) = stop {
            if interrupt && stop.load(Ordering::Acquire) {
                return Err(io::ErrorKind::ConnectionAborted.into());
            }
            wait = wait.min(STOP_POLL);
        }
        match op(wait.max(MIN_SOCKET_WAIT)) {
            Err(e) if retryable(&e) => continue,
            Err(error) => {
                // A terminal failure may have consumed the last timer slice.
                timer.wait()?;
                return Err(error);
            }
            Ok(value) => return Ok(value),
        }
    }
}

// EOF terminates the TLS read without another attempt. Service the
// timer slice that the final read may have consumed.
fn checked_read(n: usize, timer: &impl IoTimer) -> io::Result<usize> {
    if n == 0 {
        timer.wait()?;
    }
    Ok(n)
}

fn retryable(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
    )
}

impl<W: IoTimer> Read for Tcp<W> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let idle = self.progress.idle_deadline();
        let n = if idle.is_some_and(|end| end <= Instant::now()) {
            checked_read(self.try_read(buf)?, &self.timer)?
        } else {
            self.progress.read_until(
                self.deadline.get(),
                self.stop.as_ref(),
                &self.timer,
                |wait| {
                    let mut socket = &self.socket;
                    socket.set_read_timeout(Some(wait))?;
                    socket.read(buf)
                },
            )?
        };
        self.progress.ciphertext(&buf[..n]);
        Ok(n)
    }
}

impl<W: IoTimer> Write for Tcp<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        attempt(
            self.deadline.get(),
            self.stop.as_ref(),
            !self.closing.get(),
            &self.timer,
            |wait| {
                let mut socket = &self.socket;
                socket.set_write_timeout(Some(wait))?;
                socket.write(&buf[..buf.len().min(WRITE_CHUNK)])
            },
        )
    }

    fn flush(&mut self) -> io::Result<()> {
        attempt(
            self.deadline.get(),
            self.stop.as_ref(),
            !self.closing.get(),
            &self.timer,
            |wait| {
                let mut socket = &self.socket;
                socket.set_write_timeout(Some(wait))?;
                socket.flush()
            },
        )
    }
}

pub(crate) struct Wire<W>(pub(crate) TlsStream<Tcp<W>>);

impl<W> Wire<W> {
    pub(crate) fn until(&self, deadline: Instant) {
        self.0.get_ref().deadline.set(deadline);
    }

    pub(crate) fn poll_until(&self, idle: Instant) {
        self.0.get_ref().progress.begin_poll(idle);
    }

    pub(crate) fn finish_poll(&self) -> io::Result<bool> {
        self.0.get_ref().progress.finish_poll()
    }

    pub(crate) fn closing(&self) {
        self.0.get_ref().closing.set(true);
    }
}

impl<W> Drop for Wire<W> {
    fn drop(&mut self) {
        // TLS can write on drop. Only an explicit close grants a shutdown budget.
        // In particular, an expired queued send never enters Connection::send.
        let tcp = self.0.get_ref();
        if !tcp.closing.get() {
            tcp.deadline.set(Instant::now());
        }
    }
}

impl<W: IoTimer> Read for Wire<W> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        remaining(self.0.get_ref().deadline.get())?;
        let n = self.0.read(buf)?;
        // TLS may have buffered these bytes during an earlier read.
        if n > 0 {
            self.0.get_ref().progress.plaintext();
        }
        Ok(n)
    }
}

impl<W: IoTimer> Write for Wire<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        remaining(self.0.get_ref().deadline.get())?;
        self.0.write(buf)
    }
    fn flush(&mut self) -> io::Result<()> {
        remaining(self.0.get_ref().deadline.get())?;
        self.0.flush()
    }
}

#[cfg(test)]
mod tests;
