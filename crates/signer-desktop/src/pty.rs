//! This module holds a pseudo-terminal. The signer holds the master end, and the slave's path is
//! the serial port the app opens.

use nix::poll::{poll, PollFd, PollFlags, PollTimeout};
use nix::pty::openpty;
use nix::sys::termios::{cfmakeraw, tcgetattr, tcsetattr, SetArg};
use signer_core::transport::Transport;
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::AsFd;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// A `Pty` is a pseudo-terminal in raw mode, used as the signer's [`Transport`].
pub struct Pty {
    master: File,
    /// The slave end stays open, so reading the master never fails while no app has the port
    /// open.
    _slave: File,
    path: PathBuf,
}

impl Pty {
    /// `open` opens a new pseudo-terminal in raw mode, so the terminal never changes or echoes
    /// a byte of a frame.
    pub fn open() -> io::Result<Self> {
        let pair = openpty(None, None)?;
        let mut attrs = tcgetattr(&pair.slave)?;
        cfmakeraw(&mut attrs);
        tcsetattr(&pair.slave, SetArg::TCSANOW, &attrs)?;
        let path = nix::unistd::ttyname(&pair.slave)?;
        Ok(Pty {
            master: File::from(pair.master),
            _slave: File::from(pair.slave),
            path,
        })
    }

    /// `path` returns the serial port for the app to open.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Transport for Pty {
    fn read(&mut self, buf: &mut [u8], timeout: Duration) -> io::Result<usize> {
        let timeout = PollTimeout::try_from(timeout).unwrap_or(PollTimeout::MAX);
        let mut fds = [PollFd::new(self.master.as_fd(), PollFlags::POLLIN)];
        if poll(&mut fds, timeout)? == 0 {
            return Ok(0);
        }
        self.master.read(buf)
    }

    fn write_all(&mut self, bytes: &[u8]) -> io::Result<()> {
        Write::write_all(&mut self.master, bytes)
    }
}
