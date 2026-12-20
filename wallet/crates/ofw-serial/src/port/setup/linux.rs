//! Query the Linux line discipline without switching it. A switch can wait
//! indefinitely for the transmitter to drain even on a nonblocking descriptor.
#[cfg(target_os = "linux")]
use super::{attributes, check, RawFd};
use crate::Error;

// Linux UAPI line numbers come from linux/tty.h.
const N_TTY: libc::c_int = 0;

#[cfg(target_os = "linux")]
pub(super) fn check_discipline(fd: RawFd) -> Result<(), Error> {
    require_n_tty(|line| {
        // SAFETY: fd is live and TIOCGETD writes one int into line.
        check(|| unsafe { libc::ioctl(fd, libc::TIOCGETD as _, line as *mut libc::c_int) })
    })
}

fn require_n_tty(read: impl FnOnce(&mut libc::c_int) -> Result<(), Error>) -> Result<(), Error> {
    let mut line = -1;
    read(&mut line)?;
    // Raw flags cannot turn a packet discipline such as SLIP into a byte stream.
    if line != N_TTY {
        return Err(Error::SettingsRejected);
    }
    Ok(())
}

#[cfg(target_os = "linux")]
pub(super) fn silence(fd: RawFd, mut old: libc::termios) -> Result<(), Error> {
    // Stop new echoes before flushing the driver queue. Disabling IXON
    // before the flush can restart stopped output.
    let echo = libc::ECHO | libc::ECHONL;
    if old.c_lflag & echo != 0 {
        old.c_lflag &= !echo;
        // SAFETY: fd is open and old remains initialized for this synchronous call.
        check(|| unsafe { libc::tcsetattr(fd, libc::TCSANOW, &old) })?;
        if attributes(fd)?.c_lflag & echo != 0 {
            return Err(Error::SettingsRejected);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_linux_discipline_check_only_needs_a_read() {
        require_n_tty(|line| {
            *line = N_TTY;
            Ok(())
        })
        .unwrap();
        let failed = require_n_tty(|_| Err(Error::Disconnected));
        assert!(matches!(failed, Err(Error::Disconnected)));
        let missing = require_n_tty(|_| Ok(()));
        assert!(matches!(missing, Err(Error::SettingsRejected)));
    }

    #[test]
    fn incompatible_linux_line_discipline_is_rejected() {
        const N_SLIP: libc::c_int = 1;
        const N_NULL: libc::c_int = 27;
        for discipline in [N_SLIP, N_NULL] {
            let result = require_n_tty(|line| {
                *line = discipline;
                Ok(())
            });
            assert!(matches!(result, Err(Error::SettingsRejected)));
        }
    }
}
