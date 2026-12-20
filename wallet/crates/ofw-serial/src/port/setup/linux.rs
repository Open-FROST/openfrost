//! Query the Linux line discipline without switching it. A switch can wait
//! indefinitely for the transmitter to drain even on a nonblocking descriptor.
#[cfg(target_os = "linux")]
use super::{check, RawFd};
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

pub(super) fn while_stopped(
    mut flow: impl FnMut(libc::c_int) -> Result<(), Error>,
    setup: impl FnOnce() -> Result<(), Error>,
) -> Result<(), Error> {
    // XON cannot clear this local stop. Drivers such as CDC-ACM can
    // still transmit echoes before the line discipline disables them.
    flow(libc::TCOOFF)?;
    let result = setup();
    // Attempt to release our stop even if setup failed. Keep the first error.
    let resumed = flow(libc::TCOON);
    result.and(resumed)
}

pub(super) fn silence(
    mut old: libc::termios,
    apply: impl FnOnce(&libc::termios) -> Result<libc::termios, Error>,
) -> Result<(), Error> {
    const INPUT: libc::tcflag_t = libc::IXON | libc::IXANY | libc::IXOFF | libc::IMAXBEL;
    const LOCAL: libc::tcflag_t = libc::ISIG | libc::ECHO | libc::ECHONL;
    let active = |t: &libc::termios| t.c_iflag & INPUT != 0 || t.c_lflag & LOCAL != 0;
    if active(&old) {
        old.c_iflag &= !INPUT;
        old.c_lflag &= !LOCAL;
        if active(&apply(&old)?) {
            return Err(Error::SettingsRejected);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silence_blocks_flow_and_signal_characters_even_without_echo() {
        let inputs = libc::IXON | libc::IXANY | libc::IXOFF | libc::IMAXBEL;
        for echo in [0, libc::ECHO | libc::ECHONL] {
            // SAFETY: termios consists of integer fields and arrays.
            let mut old: libc::termios = unsafe { std::mem::zeroed() };
            old.c_iflag = inputs;
            old.c_lflag = echo | libc::ISIG;
            let mut called = false;
            silence(old, |quiet| {
                called = true;
                assert_eq!(quiet.c_iflag & inputs, 0);
                assert_eq!(quiet.c_lflag & (echo | libc::ISIG), 0);
                Ok(*quiet)
            })
            .unwrap();
            assert!(called);
            let result = silence(old, |_| Ok(old));
            assert!(matches!(result, Err(Error::SettingsRejected)));
        }
    }

    #[test]
    fn setup_requests_a_stop_before_verification_and_resumes_on_error() {
        use std::cell::RefCell;
        for failed in [false, true] {
            let calls = RefCell::new(Vec::new());
            let result = while_stopped(
                |op| {
                    calls.borrow_mut().push(op);
                    Ok(())
                },
                || {
                    assert_eq!(&*calls.borrow(), &[libc::TCOOFF]);
                    if failed {
                        Err(Error::SettingsRejected)
                    } else {
                        Ok(())
                    }
                },
            );
            assert_eq!(&*calls.borrow(), &[libc::TCOOFF, libc::TCOON]);
            assert_eq!(result.is_err(), failed);
        }
    }

    #[test]
    fn a_failed_stop_or_resume_prevents_a_successful_open() {
        let stopped = while_stopped(|_| Err(Error::Disconnected), || panic!("setup ran"));
        assert!(matches!(stopped, Err(Error::Disconnected)));

        let resume_fails = |op| match op {
            libc::TCOOFF => Ok(()),
            libc::TCOON => Err(Error::Disconnected),
            _ => panic!("unexpected flow command"),
        };
        let result = while_stopped(resume_fails, || Ok(()));
        assert!(matches!(result, Err(Error::Disconnected)));
        let result = while_stopped(resume_fails, || Err(Error::SettingsRejected));
        assert!(matches!(result, Err(Error::SettingsRejected)));
    }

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
