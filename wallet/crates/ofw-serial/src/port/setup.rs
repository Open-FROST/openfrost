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
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(libc::O_NOCTTY | libc::O_NONBLOCK | libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(path)
        .map_err(Error::port)?;
    let fd = file.as_raw_fd();
    // SAFETY: file holds a valid descriptor for the duration of isatty.
    if unsafe { libc::isatty(fd) } != 1 {
        return Err(Error::NotTerminal);
    }
    exclusive(&file)?;
    // The guard also releases exclusivity on every setup failure.
    let port = Port { file };
    raw_mode(fd)?;
    modem_lines(fd)?;
    Ok(port)
}

fn exclusive(file: &File) -> Result<(), Error> {
    // Some pseudo-terminals accept TIOCEXCL but allow a second open. The advisory
    // lock also closes the race between two wallet opens before either reaches ioctl.
    file.try_lock().map_err(|e| match e {
        std::fs::TryLockError::WouldBlock => Error::Busy,
        std::fs::TryLockError::Error(e) => Error::port(e),
    })?;
    // SAFETY: file owns this open descriptor. TIOCEXCL has no payload.
    check(unsafe {
        libc::ioctl(
            file.as_raw_fd(),
            libc::TIOCEXCL as _,
            std::ptr::null_mut::<libc::c_void>(),
        )
    })
}

fn check(result: libc::c_int) -> Result<(), Error> {
    if result < 0 {
        return Err(Error::port(io::Error::last_os_error()));
    }
    Ok(())
}

fn raw_mode(fd: RawFd) -> Result<(), Error> {
    let mut settings = MaybeUninit::<libc::termios>::zeroed();
    // SAFETY: the port owns fd and the output has the size and alignment of termios.
    check(unsafe { libc::tcgetattr(fd, settings.as_mut_ptr()) })?;
    // SAFETY: all termios fields are integers or arrays of integers. Zero is valid
    // even for trailing fields that tcgetattr can leave untouched on musl.
    let mut settings = unsafe { settings.assume_init() };
    // SAFETY: settings is an exclusively borrowed, initialized termios.
    unsafe { libc::cfmakeraw(&mut settings) };
    // A previous opener can leave FLUSHO set and silently discard our first write.
    settings.c_lflag = 0;
    // Do not inherit flow control, parity, an extra stop bit or hangup-on-close.
    settings.c_cflag = libc::CS8 | libc::CLOCAL | libc::CREAD;
    settings.c_iflag &= !(libc::IXON | libc::IXOFF | libc::IXANY);
    settings.c_cc[libc::VMIN] = 1;
    settings.c_cc[libc::VTIME] = 0;
    // SAFETY: settings is writable and LINE_SPEED is a supported termios speed.
    check(unsafe { libc::cfsetspeed(&mut settings, LINE_SPEED) })?;
    // SAFETY: fd is live and settings stays initialized through the synchronous call.
    check(unsafe { libc::tcsetattr(fd, libc::TCSANOW, &settings) })
}

fn modem_lines(fd: RawFd) -> Result<(), Error> {
    // Request both CDC control lines together, without pulsing either line to reset the board.
    let lines: libc::c_int = libc::TIOCM_DTR | libc::TIOCM_RTS;
    // SAFETY: fd is live and TIOCMBIS reads one int from the supplied pointer.
    let rc = unsafe { libc::ioctl(fd, libc::TIOCMBIS, &lines as *const libc::c_int) };
    if rc < 0 {
        let error = io::Error::last_os_error();
        // Pseudo-terminals and some USB drivers expose no modem control lines.
        if !matches!(
            error.raw_os_error(),
            Some(libc::ENOTTY | libc::ENOTSUP | libc::EINVAL)
        ) {
            return Err(Error::port(error));
        }
    }
    Ok(())
}
