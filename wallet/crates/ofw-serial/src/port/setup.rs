use super::syscall::{check, retry_interrupted};
use super::Port;
use crate::Error;
use std::fs::{File, OpenOptions};
use std::io;
use std::mem::MaybeUninit;
use std::os::fd::{AsRawFd, RawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

const LINE_SPEED: libc::speed_t = libc::B19200;

pub(super) fn open(path: &Path) -> Result<Port, Error> {
    let name = path.as_os_str().as_bytes();
    if name.len() >= libc::PATH_MAX as usize || !path.is_absolute() || name.contains(&0) {
        return Err(Error::InvalidPath);
    }
    let mut options = OpenOptions::new();
    options
        .read(true)
        .write(true)
        .custom_flags(libc::O_NOCTTY | libc::O_NONBLOCK | libc::O_NOFOLLOW | libc::O_CLOEXEC);
    let file = retry_interrupted(|| options.open(path).map_err(Error::port))?;
    let fd = file.as_raw_fd();
    retry_interrupted(|| check_terminal(fd))?;
    exclusive(&file)?;
    // Run the same cleanup after any later setup failure as on a normal close.
    let port = Port { file };
    #[cfg(target_os = "linux")]
    check_discipline(fd)?;
    raw_mode(fd)?;
    retry_interrupted(|| modem_lines(fd))?;
    Ok(port)
}

fn check_terminal(fd: RawFd) -> Result<(), Error> {
    // SAFETY: isatty queries an integer descriptor and reports invalid descriptors as errors.
    if unsafe { libc::isatty(fd) } != 1 {
        return Err(Error::port(io::Error::last_os_error()));
    }
    Ok(())
}

fn exclusive(file: &File) -> Result<(), Error> {
    // Some pseudo-terminals accept TIOCEXCL but allow a second open. The advisory
    // lock also closes the race between two wallet opens before either reaches ioctl.
    retry_interrupted(|| {
        file.try_lock().map_err(|e| match e {
            std::fs::TryLockError::WouldBlock => Error::Busy,
            std::fs::TryLockError::Error(e) => Error::port(e),
        })
    })?;
    // SAFETY: file owns this open descriptor. TIOCEXCL has no payload.
    check(|| unsafe {
        libc::ioctl(
            file.as_raw_fd(),
            libc::TIOCEXCL as _,
            std::ptr::null_mut::<libc::c_void>(),
        )
    })
}

#[cfg(target_os = "linux")]
fn check_discipline(fd: RawFd) -> Result<(), Error> {
    let mut line: libc::c_int = -1;
    // SAFETY: fd is live and TIOCGETD writes one int into line.
    check(|| unsafe { libc::ioctl(fd, libc::TIOCGETD as _, &mut line as *mut libc::c_int) })?;
    require_n_tty(line)
}

#[cfg(any(target_os = "linux", test))]
fn require_n_tty(line: libc::c_int) -> Result<(), Error> {
    // Raw flags cannot turn a packet discipline such as SLIP into a byte stream.
    const N_TTY: libc::c_int = 0;
    if line != N_TTY {
        return Err(Error::SettingsRejected);
    }
    Ok(())
}

fn attributes(fd: RawFd) -> Result<libc::termios, Error> {
    let mut settings = MaybeUninit::<libc::termios>::zeroed();
    // SAFETY: the port owns fd and the output has the size and alignment of termios.
    check(|| unsafe { libc::tcgetattr(fd, settings.as_mut_ptr()) })?;
    // SAFETY: all termios fields are integers or arrays of integers. Zero is valid
    // even for trailing fields that tcgetattr can leave untouched on musl.
    Ok(unsafe { settings.assume_init() })
}

fn requested(mut settings: libc::termios) -> Result<libc::termios, Error> {
    // cfmakeraw can leave input conversions or output flushing from a prior opener.
    settings.c_iflag = 0;
    settings.c_oflag = 0;
    settings.c_lflag = 0;
    settings.c_cflag = libc::CS8 | libc::CLOCAL | libc::CREAD;
    settings.c_cc[libc::VMIN] = 1;
    settings.c_cc[libc::VTIME] = 0;
    // SAFETY: settings is writable and LINE_SPEED is a supported termios speed.
    check(|| unsafe { libc::cfsetspeed(&mut settings, LINE_SPEED) })?;
    Ok(settings)
}

fn speeds_match(input: libc::speed_t, output: libc::speed_t) -> bool {
    // musl can report zero for an input speed that follows the output speed.
    output == LINE_SPEED && (input == 0 || input == LINE_SPEED)
}

fn control_flags(flags: libc::tcflag_t) -> libc::tcflag_t {
    // Linux can encode that same choice in the input baud bits of c_cflag.
    #[cfg(target_os = "linux")]
    if flags & libc::CIBAUD == LINE_SPEED << libc::IBSHIFT {
        return flags & !libc::CIBAUD;
    }
    flags
}

fn verify(wanted: &libc::termios, actual: &libc::termios) -> Result<(), Error> {
    // SAFETY: actual is initialized and remains borrowed through both calls.
    let (input, output) = unsafe { (libc::cfgetispeed(actual), libc::cfgetospeed(actual)) };
    if actual.c_iflag != wanted.c_iflag
        || actual.c_oflag != wanted.c_oflag
        || actual.c_lflag != wanted.c_lflag
        || control_flags(actual.c_cflag) != control_flags(wanted.c_cflag)
        || actual.c_cc[libc::VMIN] != wanted.c_cc[libc::VMIN]
        || actual.c_cc[libc::VTIME] != wanted.c_cc[libc::VTIME]
        || !speeds_match(input, output)
    {
        return Err(Error::SettingsRejected);
    }
    Ok(())
}

fn raw_mode(fd: RawFd) -> Result<(), Error> {
    let settings = requested(attributes(fd)?)?;
    // Changing IXON can restart output. Discard the previous session's bytes first.
    // SAFETY: the port owns fd and TCOFLUSH discards queued output.
    check(|| unsafe { libc::tcflush(fd, libc::TCOFLUSH) })?;
    // SAFETY: fd is live and settings stays initialized through the synchronous call.
    check(|| unsafe { libc::tcsetattr(fd, libc::TCSANOW, &settings) })?;
    // A driver can report success after applying only part of the request.
    verify(&settings, &attributes(fd)?)?;
    // The old discipline could still echo or translate incoming bytes during setup.
    // SAFETY: the port owns fd and TCIOFLUSH selects both terminal queues.
    check(|| unsafe { libc::tcflush(fd, libc::TCIOFLUSH) })?;
    // Disabling flow control does not undo an earlier output stop.
    // SAFETY: the port owns fd and TCOON resumes output without sending a control byte.
    check(|| unsafe { libc::tcflow(fd, libc::TCOON) })
}

fn modem_lines(fd: RawFd) -> Result<(), Error> {
    // Request both CDC control lines together, without pulsing either line to reset the board.
    let lines: libc::c_int = libc::TIOCM_DTR | libc::TIOCM_RTS;
    // SAFETY: fd is live and TIOCMBIS reads one int from the supplied pointer.
    let rc = unsafe { libc::ioctl(fd, libc::TIOCMBIS, &lines as *const libc::c_int) };
    if rc < 0 {
        return modem_error(io::Error::last_os_error());
    }
    Ok(())
}

fn modem_error(error: io::Error) -> Result<(), Error> {
    // Pseudo-terminals and some USB drivers expose no modem control lines.
    match error.raw_os_error() {
        #[cfg(target_os = "macos")]
        Some(libc::EOPNOTSUPP) => Ok(()),
        Some(libc::ENOTTY | libc::ENOTSUP | libc::EINVAL) => Ok(()),
        _ => Err(Error::port(error)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_settings_are_rejected() {
        // SAFETY: termios consists entirely of integer fields and integer arrays.
        let raw = requested(unsafe { std::mem::zeroed() }).unwrap();
        verify(&raw, &raw).unwrap();
        let mut actual = raw;
        actual.c_lflag |= libc::ICANON;
        assert!(matches!(
            verify(&raw, &actual),
            Err(Error::SettingsRejected)
        ));
        actual = raw;
        actual.c_cflag |= libc::CSTOPB;
        assert!(verify(&raw, &actual).is_err());
        actual = raw;
        actual.c_cc[libc::VMIN] = 0;
        assert!(verify(&raw, &actual).is_err());
        actual = raw;
        actual.c_cc[libc::VTIME] = 1;
        assert!(verify(&raw, &actual).is_err());
        actual = raw;
        // SAFETY: actual is initialized and B9600 is a standard speed.
        assert_eq!(unsafe { libc::cfsetspeed(&mut actual, libc::B9600) }, 0);
        assert!(verify(&raw, &actual).is_err());
    }

    #[test]
    fn terminal_check_preserves_system_errors() {
        assert!(
            matches!(check_terminal(-1), Err(Error::Io(e)) if e.raw_os_error() == Some(libc::EBADF))
        );
        for errno in [libc::EIO, libc::ENODEV, libc::ENXIO] {
            assert!(matches!(
                Error::port(io::Error::from_raw_os_error(errno)),
                Error::Disconnected
            ));
        }
    }

    #[test]
    fn modem_control_tolerates_both_unsupported_codes() {
        for errno in [libc::ENOTSUP, libc::EOPNOTSUPP] {
            modem_error(io::Error::from_raw_os_error(errno)).unwrap();
        }
        assert!(matches!(
            modem_error(io::Error::from_raw_os_error(libc::EIO)),
            Err(Error::Disconnected)
        ));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn modem_control_reports_power_loss_as_disconnect() {
        for errno in [libc::EPWROFF, libc::EDEVERR] {
            assert!(matches!(
                modem_error(io::Error::from_raw_os_error(errno)),
                Err(Error::Disconnected)
            ));
        }
    }

    #[test]
    fn zero_input_speed_follows_only_the_requested_output_speed() {
        assert!(speeds_match(0, LINE_SPEED));
        assert!(speeds_match(LINE_SPEED, LINE_SPEED));
        assert!(!speeds_match(0, libc::B9600));
        assert!(!speeds_match(libc::B9600, LINE_SPEED));
        assert!(!speeds_match(LINE_SPEED, 0));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn explicit_and_implicit_input_baud_bits_agree() {
        let flags = libc::CS8 | libc::CREAD | LINE_SPEED;
        assert_eq!(control_flags(flags | (LINE_SPEED << libc::IBSHIFT)), flags);
        assert_ne!(control_flags(flags | (libc::B9600 << libc::IBSHIFT)), flags);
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
