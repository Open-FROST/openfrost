//! An exclusively opened callout with nonblocking system calls and absolute deadlines.

mod setup;
mod syscall;

use crate::Error;
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

// Limit the work a continuously ready peer can keep in a single system call.
const MAX_TRANSFER: usize = 256;
const FINAL_RETRY: Duration = Duration::from_micros(100);

static RELEASE_FAILURES: AtomicUsize = AtomicUsize::new(0);

/// An exclusive raw serial port. Drop requests release of exclusivity and closes the descriptor.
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
        let result = syscall::check(|| unsafe {
            libc::ioctl(
                self.file.as_raw_fd(),
                libc::TIOCNXCL as _,
                std::ptr::null_mut::<libc::c_void>(),
            )
        });
        if result.is_err() {
            RELEASE_FAILURES.fetch_add(1, Ordering::Relaxed);
        }
    }
}

impl Port {
    /// Returns the process-wide count of failed attempts to release terminal exclusivity.
    pub fn release_failures() -> usize {
        RELEASE_FAILURES.load(Ordering::Relaxed)
    }

    /// Reads up to 256 available bytes into `out`. An empty buffer returns zero immediately.
    /// A nonempty read returns a positive count, a timeout or a transport error.
    pub fn read(&mut self, out: &mut [u8], deadline: Instant) -> Result<usize, Error> {
        if out.is_empty() {
            return Ok(0);
        }
        let len = out.len().min(MAX_TRANSFER);
        self.transfer(libc::POLLIN, deadline, |file| file.read(&mut out[..len]))
    }

    /// Writes one chunk, returning the number accepted by the driver. Empty input returns zero.
    /// Each attempt submits at most 256 bytes. Retry the suffix with the same deadline.
    pub fn write(&mut self, bytes: &[u8], deadline: Instant) -> Result<usize, Error> {
        if bytes.is_empty() {
            return Ok(0);
        }
        let chunk = &bytes[..bytes.len().min(MAX_TRANSFER)];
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
            wait_until(deadline, |millis| poll_ready(&mut poll, millis))?;
            // Readiness may be stale. Keep O_NONBLOCK set for every actual transfer.
            match attempt(&mut self.file) {
                Ok(0) => return Err(Error::Disconnected),
                Ok(n) => return Ok(n),
                Err(e) if e.kind() == io::ErrorKind::WouldBlock && hung_up(&poll) => {
                    return Err(Error::Disconnected);
                }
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

fn hung_up(poll: &libc::pollfd) -> bool {
    poll.revents & (libc::POLLHUP | libc::POLLERR) != 0
}

fn ready(poll: &libc::pollfd) -> Result<bool, Error> {
    // A hung-up peer can still have readable bytes. Never write on a hangup.
    let draining = poll.events == libc::POLLIN && poll.revents & libc::POLLIN != 0;
    if poll.revents & libc::POLLNVAL != 0 || (hung_up(poll) && !draining) {
        return Err(Error::Disconnected);
    }
    Ok(poll.revents & poll.events != 0)
}

fn poll_ready(poll: &mut libc::pollfd, millis: libc::c_int) -> Result<bool, Error> {
    // SAFETY: poll points to one writable pollfd whose descriptor remains open.
    let rc = unsafe { libc::poll(poll, 1, millis) };
    if rc < 0 {
        let error = io::Error::last_os_error();
        if retry(&error) {
            return Ok(false);
        }
        return Err(Error::port(error));
    }
    if rc == 0 {
        return Ok(false);
    }
    ready(poll)
}

fn wait_until(
    deadline: Instant,
    mut poll: impl FnMut(libc::c_int) -> Result<bool, Error>,
) -> Result<(), Error> {
    loop {
        let millis = timeout(deadline)?;
        if poll(millis)? {
            timeout(deadline)?;
            return Ok(());
        }
        if millis == 0 {
            // poll cannot sleep for a fraction of a millisecond. Avoid a tight retry loop.
            let left = deadline.saturating_duration_since(Instant::now());
            pause_once(left, sleep)?;
        }
    }
}

fn pause_once(
    left: Duration,
    sleep: impl FnOnce(&libc::timespec) -> io::Result<()>,
) -> Result<(), Error> {
    if left.is_zero() {
        return Ok(());
    }
    let request = libc::timespec {
        tv_sec: 0,
        tv_nsec: left.min(FINAL_RETRY).subsec_nanos() as libc::c_long,
    };
    match sleep(&request) {
        // The next poll recomputes the time left, including time spent in signal handlers.
        Err(e) if e.kind() == io::ErrorKind::Interrupted => Ok(()),
        result => result.map_err(Error::port),
    }
}

fn sleep(request: &libc::timespec) -> io::Result<()> {
    // SAFETY: request stays live through the call. A null output discards any time left.
    if unsafe { libc::nanosleep(request, std::ptr::null_mut()) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::fd::OwnedFd;

    #[test]
    fn read_drains_the_last_bytes_before_disconnect() {
        // Unlike some PTYs a pipe retains its buffer after its writer closes.
        let (reader, mut writer) = io::pipe().unwrap();
        writer.write_all(b"tail").unwrap();
        drop(writer);
        let mut port = Port {
            file: File::from(OwnedFd::from(reader)),
        };
        let deadline = Instant::now() + Duration::from_secs(1);
        let mut bytes = [0; 2];
        for chunk in [b"ta", b"il"] {
            assert_eq!(port.read(&mut bytes, deadline).unwrap(), chunk.len());
            assert_eq!(&bytes, chunk);
        }
        assert!(matches!(
            port.read(&mut bytes, deadline),
            Err(Error::Disconnected)
        ));
    }

    #[test]
    fn only_readable_data_takes_precedence_over_hangup_or_error() {
        for flag in [libc::POLLHUP, libc::POLLERR] {
            let mut poll = libc::pollfd {
                fd: -1,
                events: libc::POLLIN,
                revents: flag,
            };
            assert!(matches!(ready(&poll), Err(Error::Disconnected)));
            poll.revents |= libc::POLLIN;
            assert!(ready(&poll).unwrap());
            poll.revents |= libc::POLLNVAL;
            assert!(matches!(ready(&poll), Err(Error::Disconnected)));
            poll.events = libc::POLLOUT;
            poll.revents = libc::POLLOUT | flag;
            assert!(matches!(ready(&poll), Err(Error::Disconnected)));
        }
    }

    #[test]
    fn final_pause_returns_to_the_deadline_after_one_interruption() {
        let mut calls = 0;
        pause_once(FINAL_RETRY * 2, |request| {
            calls += 1;
            assert_eq!(request.tv_sec, 0);
            assert_eq!(request.tv_nsec as u128, FINAL_RETRY.as_nanos());
            Err(io::Error::from_raw_os_error(libc::EINTR))
        })
        .unwrap();
        assert_eq!(calls, 1);
        let left = FINAL_RETRY / 2;
        let result = pause_once(left, |request| {
            assert_eq!(request.tv_nsec as u128, left.as_nanos());
            Err(io::Error::from_raw_os_error(libc::EINVAL))
        });
        assert!(matches!(result, Err(Error::Io(e)) if e.raw_os_error()==Some(libc::EINVAL)));
        pause_once(Duration::ZERO, |_| panic!("expired")).unwrap();
    }

    #[test]
    fn idle_submillisecond_wait_limits_poll_attempts() {
        let deadline = Instant::now() + Duration::from_micros(900);
        let mut attempts = 0;
        let result = wait_until(deadline, |millis| {
            assert_eq!(millis, 0);
            attempts += 1;
            Ok(false)
        });
        assert!(matches!(result, Err(Error::Timeout)));
        assert!(Instant::now() >= deadline);
        assert!(attempts <= 10, "{attempts} polls");
    }

    #[test]
    fn drop_counts_an_unsuccessful_exclusivity_release() {
        // A pipe cannot accept TIOCNXCL.
        let (reader, _writer) = io::pipe().unwrap();
        let port = Port {
            file: File::from(OwnedFd::from(reader)),
        };
        let before = Port::release_failures();
        drop(port);
        assert!(Port::release_failures() > before);
    }
}
