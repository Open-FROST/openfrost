//! Keep the interruption budget outside the individual native open.
use super::{retry_interrupted, Error};
use std::ffi::{CStr, CString};
use std::fs::File;
use std::io;
use std::os::fd::FromRawFd;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

const FLAGS: libc::c_int =
    libc::O_RDWR | libc::O_NOCTTY | libc::O_NONBLOCK | libc::O_NOFOLLOW | libc::O_CLOEXEC;

pub(super) fn open(path: &Path) -> Result<File, Error> {
    open_file(path, open_once)
}

fn open_file(
    path: &Path,
    mut attempt: impl FnMut(&CStr) -> io::Result<File>,
) -> Result<File, Error> {
    let name = path.as_os_str().as_bytes();
    if name.len() >= libc::PATH_MAX as usize || !path.is_absolute() {
        return Err(Error::InvalidPath);
    }
    let path = CString::new(name).map_err(|_| Error::InvalidPath)?;
    retry_interrupted(|| attempt(&path).map_err(Error::port))
}

fn open_once(path: &CStr) -> io::Result<File> {
    // OpenOptions retries interruptions internally, hiding them from our limit.
    // SAFETY: path is a live NUL-terminated name. FLAGS do not request creation
    // or a temporary file, so open needs no mode argument.
    let fd = unsafe { libc::open(path.as_ptr(), FLAGS) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: open returned a fresh descriptor. File takes sole ownership.
    Ok(unsafe { File::from_raw_fd(fd) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::fd::AsRawFd;

    #[test]
    fn the_ninth_interrupted_device_open_is_final() {
        const ATTEMPTS: usize = 9;
        let mut attempts = 0;
        let path = Path::new("/dev/null");
        let result = open_file(path, |name| {
            assert_eq!(name.to_bytes(), b"/dev/null");
            attempts += 1;
            if attempts > ATTEMPTS {
                return open_once(name);
            }
            Err(io::Error::from_raw_os_error(libc::EINTR))
        });
        assert!(matches!(result, Err(Error::Io(e)) if e.raw_os_error() == Some(libc::EINTR)));
        assert_eq!(attempts, ATTEMPTS);
    }

    #[test]
    fn device_open_preserves_flags_after_an_interruption() {
        let mut interrupted = true;
        let file = open_file(Path::new("/dev/null"), |name| {
            if std::mem::take(&mut interrupted) {
                return Err(io::Error::from_raw_os_error(libc::EINTR));
            }
            open_once(name)
        })
        .unwrap();
        let fd = file.as_raw_fd();
        // SAFETY: file owns fd. These two queries take no additional arguments.
        let (flags, descriptor) = unsafe {
            (
                libc::fcntl(fd, libc::F_GETFL),
                libc::fcntl(fd, libc::F_GETFD),
            )
        };
        assert!(flags >= 0 && descriptor >= 0);
        assert_eq!(flags & libc::O_ACCMODE, libc::O_RDWR);
        assert_ne!(flags & libc::O_NONBLOCK, 0);
        assert_ne!(descriptor & libc::FD_CLOEXEC, 0);
    }
}
