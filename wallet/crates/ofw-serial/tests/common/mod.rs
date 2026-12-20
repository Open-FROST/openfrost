use std::ffi::{CStr, OsStr};
use std::fs::File;
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;
use std::ptr;

pub struct Pair {
    pub master: File,
    pub slave: File,
    pub path: PathBuf,
}

impl Pair {
    pub fn new() -> Self {
        let mut master = -1;
        let mut slave = -1;
        // SAFETY: both outputs are writable. Null optional pointers skip the unbounded name
        // output and ask for the default terminal settings and window size.
        let rc = unsafe {
            libc::openpty(
                &mut master,
                &mut slave,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
            )
        };
        assert_eq!(rc, 0, "{}", std::io::Error::last_os_error());
        // SAFETY: openpty succeeded, transferring two distinct open descriptors to us.
        let (master, slave) = unsafe { (File::from_raw_fd(master), File::from_raw_fd(slave)) };
        let mut buf = [0u8; libc::PATH_MAX as usize];
        // SAFETY: slave is live and buf is writable for the supplied byte count.
        let rc = unsafe { libc::ttyname_r(slave.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len()) };
        assert_eq!(rc, 0);
        let path = CStr::from_bytes_until_nul(&buf).unwrap().to_bytes();
        Self {
            master,
            slave,
            path: OsStr::from_bytes(path).into(),
        }
    }
}
