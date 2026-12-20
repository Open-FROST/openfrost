//! Linux keeps pending echoes in the line discipline, outside both terminal queues.
#[cfg(target_os = "linux")]
use super::{attributes, check, RawFd};
use crate::Error;

// These are the Linux UAPI line numbers in linux/tty.h.
const N_TTY: libc::c_int = 0;
const N_NULL: libc::c_int = 27;

#[cfg(target_os = "linux")]
pub(super) fn check_discipline(fd: RawFd) -> Result<(), Error> {
    let mut line: libc::c_int = -1;
    // SAFETY: fd is live and TIOCGETD writes one int into line.
    check(|| unsafe { libc::ioctl(fd, libc::TIOCGETD as _, &mut line as *mut libc::c_int) })?;
    require_n_tty(line)
}

fn require_n_tty(line: libc::c_int) -> Result<(), Error> {
    // Raw flags cannot turn a packet discipline such as SLIP into a byte stream.
    if line != N_TTY {
        return Err(Error::SettingsRejected);
    }
    Ok(())
}

#[cfg(target_os = "linux")]
pub(super) fn silence(fd: RawFd, mut old: libc::termios) -> Result<(), Error> {
    // Clearing IXON can release pending echoes. Keep flow control in place until
    // the old discipline is gone. Its replacement must start with echo disabled.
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

#[cfg(target_os = "linux")]
pub(super) fn restart(fd: RawFd) -> Result<(), Error> {
    reset_echoes(|line| {
        // SAFETY: the port owns fd and TIOCSETD reads one initialized integer.
        check(|| unsafe { libc::ioctl(fd, libc::TIOCSETD as _, &line as *const libc::c_int) })
    })?;
    check_discipline(fd)
}

fn reset_echoes(mut select: impl FnMut(libc::c_int) -> Result<(), Error>) -> Result<(), Error> {
    // Selecting N_TTY twice keeps the old buffer. N_NULL discards the old
    // discipline without interpreting incoming bytes as a different protocol.
    select(N_NULL)?;
    select(N_TTY)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pending_echoes_require_a_fresh_linux_line_discipline() {
        let mut changes = Vec::new();
        reset_echoes(|line| {
            changes.push(line);
            Ok(())
        })
        .unwrap();
        assert_eq!(changes, [N_NULL, N_TTY]);
        for failed in [N_NULL, N_TTY] {
            changes.clear();
            let result = reset_echoes(|line| {
                changes.push(line);
                if line == failed {
                    Err(Error::SettingsRejected)
                } else {
                    Ok(())
                }
            });
            assert!(matches!(result, Err(Error::SettingsRejected)));
            assert_eq!(changes.last(), Some(&failed));
        }
    }

    #[test]
    fn incompatible_linux_line_discipline_is_rejected() {
        const N_SLIP: libc::c_int = 1;
        assert!(matches!(
            require_n_tty(N_SLIP),
            Err(Error::SettingsRejected)
        ));
        require_n_tty(0).unwrap();
    }
}
