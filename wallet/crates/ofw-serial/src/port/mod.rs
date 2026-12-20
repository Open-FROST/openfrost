//! An exclusively opened callout with nonblocking system calls and absolute deadlines.

mod setup;

use crate::Error;
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::path::Path;
use std::time::Instant;

// Keep a continuously draining peer from holding one write for an entire message.
const MAX_WRITE: usize = 256;

/// An exclusive raw serial port. Dropping it releases exclusivity and closes the descriptor.
#[derive(Debug)]
pub struct Port {
    file: File,
}

/// Opens a callout path in raw 19,200 baud 8N1 mode, without acquiring a controlling terminal.
///
/// The final path component must be a device node. A missing port returns [`Error::Disconnected`].
pub fn open(path: impl AsRef<Path>) -> Result<Port, Error> {
    setup::open(path.as_ref())
}

impl Drop for Port {
    fn drop(&mut self) {
        // A peer may keep the terminal live after this descriptor closes.
        // SAFETY: the file still owns the descriptor and TIOCNXCL has no payload.
        unsafe {
            libc::ioctl(
                self.file.as_raw_fd(),
                libc::TIOCNXCL as _,
                std::ptr::null_mut::<libc::c_void>(),
            )
        };
    }
}

impl Port {
    /// Reads one available chunk into `out`. An empty buffer returns zero immediately.
    /// A nonempty read returns a positive count, a timeout or a transport error.
    pub fn read(&mut self, out: &mut [u8], deadline: Instant) -> Result<usize, Error> {
        if out.is_empty() {
            return Ok(0);
        }
        self.transfer(libc::POLLIN, deadline, |file| file.read(out))
    }

    /// Writes one chunk, returning the number accepted by the driver. Empty input returns zero.
    /// Each attempt submits at most 256 bytes. Retry the suffix with the same deadline.
    pub fn write(&mut self, bytes: &[u8], deadline: Instant) -> Result<usize, Error> {
        if bytes.is_empty() {
            return Ok(0);
        }
        let chunk = &bytes[..bytes.len().min(MAX_WRITE)];
        self.transfer(libc::POLLOUT, deadline, |file| file.write(chunk))
    }

    fn transfer(
        &mut self,
        event: libc::c_short,
        deadline: Instant,
        mut attempt: impl FnMut(&mut File) -> io::Result<usize>,
    ) -> Result<usize, Error> {
        let mut poll = libc::pollfd {
            fd: self.file.as_raw_fd(),
            events: event,
            revents: 0,
        };
        loop {
            wait(&mut poll, deadline)?;
            // Readiness may be stale. Keep O_NONBLOCK set for every actual transfer.
            match attempt(&mut self.file) {
                Ok(0) => return Err(Error::Disconnected),
                Ok(n) => return Ok(n),
                Err(e) if retry(&e) => continue,
                Err(e) => return Err(Error::port(e)),
            }
        }
    }
}

fn retry(e: &io::Error) -> bool {
    matches!(
        e.kind(),
        io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock
    )
}

fn timeout(deadline: Instant) -> Result<libc::c_int, Error> {
    let left = deadline.saturating_duration_since(Instant::now());
    if left.is_zero() {
        return Err(Error::Timeout);
    }
    // Round down and retry the final fraction. A negative poll timeout waits forever.
    Ok(libc::c_int::try_from(left.as_millis()).unwrap_or(libc::c_int::MAX))
}

fn wait(poll: &mut libc::pollfd, deadline: Instant) -> Result<(), Error> {
    loop {
        let millis = timeout(deadline)?;
        // SAFETY: poll points to one writable pollfd whose descriptor remains open.
        let rc = unsafe { libc::poll(poll, 1, millis) };
        if rc < 0 {
            let error = io::Error::last_os_error();
            if retry(&error) {
                continue;
            }
            return Err(Error::port(error));
        }
        if rc == 0 {
            continue;
        }
        if poll.revents & (libc::POLLHUP | libc::POLLERR | libc::POLLNVAL) != 0 {
            return Err(Error::Disconnected);
        }
        if poll.revents & poll.events != 0 {
            timeout(deadline)?;
            return Ok(());
        }
    }
}
