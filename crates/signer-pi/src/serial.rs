//! The link to the app is the USB serial gadget's tty, `/dev/ttyGS0`, used as a [`Transport`].
//!
//! The port comes and goes with the cable. When the host goes, the tty hangs up, and the link
//! opens it again when it next reads. A frame that can't reach the host whole is reported as
//! `TimedOut`, and the session starts over. The app finds the signer again with magic bytes
//! when it comes back.

use nix::libc;
use nix::poll::{poll, PollFd, PollFlags, PollTimeout};
use nix::sys::termios::{cfmakeraw, tcgetattr, tcsetattr, ControlFlags, SetArg};
use signer_core::transport::Transport;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::fd::AsFd;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// This is how long a write may wait for the host to read. A host that reads nothing for this
/// long has gone, or hung, so what is left of the frame is dropped.
const WRITE_TIMEOUT: Duration = Duration::from_secs(2);

/// A `SerialLink` is the USB gadget's tty as the session's [`Transport`]. It opens the tty again
/// after the host hangs up.
pub struct SerialLink {
    path: PathBuf,
    port: Option<File>,
}

impl SerialLink {
    /// `new` makes the link over the tty at `path`, which opens when first used.
    pub fn new(path: &Path) -> Self {
        SerialLink {
            path: path.into(),
            port: None,
        }
    }

    fn port(&mut self) -> Option<&mut File> {
        if self.port.is_none() {
            self.port = open_raw(&self.path).ok();
        }
        self.port.as_mut()
    }

    /// `hang_up` handles a host that has gone. It closes the port, and waits out the read's time
    /// before trying again, so a port that stays hung up isn't polled in a tight loop.
    fn hang_up(&mut self, timeout: Duration) -> io::Result<usize> {
        self.port = None;
        std::thread::sleep(timeout);
        Ok(0)
    }
}

/// `open_raw` opens the tty without making it the controlling terminal, non-blocking, in raw
/// mode, with no echo and every byte unchanged. It sets `CLOCAL`, so the host's modem lines don't
/// matter.
fn open_raw(path: &Path) -> io::Result<File> {
    let port = OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(libc::O_NOCTTY | libc::O_NONBLOCK)
        .open(path)?;
    let mut attrs = tcgetattr(&port)?;
    cfmakeraw(&mut attrs);
    attrs
        .control_flags
        .insert(ControlFlags::CLOCAL | ControlFlags::CREAD);
    tcsetattr(&port, SetArg::TCSANOW, &attrs)?;
    Ok(port)
}

impl Transport for SerialLink {
    fn read(&mut self, buf: &mut [u8], timeout: Duration) -> io::Result<usize> {
        let Some(port) = self.port() else {
            std::thread::sleep(timeout);
            return Ok(0);
        };
        let ready = wait_for(port, PollFlags::POLLIN, timeout)?;
        match ready {
            None => Ok(0),
            Some(events) if !events.contains(PollFlags::POLLIN) => self.hang_up(timeout),
            Some(_) => match port.read(buf) {
                Ok(0) => self.hang_up(timeout),
                Ok(n) => Ok(n),
                Err(e) if is_retry(&e) => Ok(0),
                Err(e) if is_hang_up(&e) => self.hang_up(timeout),
                Err(e) => Err(e),
            },
        }
    }

    /// `write_all` writes the frame whole, or returns `TimedOut` when no host is there or the
    /// host stopped reading partway. Once part of a frame is lost, the rest is dropped and
    /// the port closed, so no later frame is written onto the end of half a frame. The session
    /// then starts over.
    fn write_all(&mut self, mut bytes: &[u8]) -> io::Result<()> {
        let deadline = Instant::now() + WRITE_TIMEOUT;
        let Some(port) = self.port() else {
            return Err(undelivered());
        };
        while !bytes.is_empty() {
            match port.write(bytes) {
                Ok(n) => bytes = &bytes[n..],
                Err(e) if is_retry(&e) => {
                    let left = deadline.saturating_duration_since(Instant::now());
                    if wait_for(port, PollFlags::POLLOUT, left)?.is_none() {
                        break;
                    }
                }
                Err(e) if is_hang_up(&e) => break,
                Err(e) => return Err(e),
            }
        }
        if bytes.is_empty() {
            return Ok(());
        }
        self.port = None;
        Err(undelivered())
    }
}

fn undelivered() -> io::Error {
    io::Error::new(
        io::ErrorKind::TimedOut,
        "the frame didn't reach the app whole",
    )
}

/// `wait_for` returns the events on `port` once one of `wanted` (or a hang-up) is ready, or `None`
/// after `timeout`.
fn wait_for(port: &File, wanted: PollFlags, timeout: Duration) -> io::Result<Option<PollFlags>> {
    let mut fds = [PollFd::new(port.as_fd(), wanted)];
    let timeout = PollTimeout::try_from(timeout).unwrap_or(PollTimeout::MAX);
    match poll(&mut fds, timeout) {
        Ok(0) | Err(nix::errno::Errno::EINTR) => Ok(None),
        Ok(_) => Ok(Some(fds[0].revents().unwrap_or(PollFlags::empty()))),
        Err(e) => Err(e.into()),
    }
}

fn is_retry(e: &io::Error) -> bool {
    matches!(
        e.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
    )
}

/// `is_hang_up` says whether `e` is the error a tty returns once its host has gone.
fn is_hang_up(e: &io::Error) -> bool {
    e.raw_os_error() == Some(libc::EIO)
}
