use std::ffi::{CStr, OsStr};
use std::fs::File;
use std::io::{self, Read};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;
use std::ptr;
use std::time::{Duration, Instant};

const RETRY: Duration = Duration::from_millis(1);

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
        // SAFETY: master is live. F_SETFL takes the new status flags as an int.
        let rc = unsafe { libc::fcntl(master.as_raw_fd(), libc::F_SETFL, libc::O_NONBLOCK) };
        assert_eq!(rc, 0);
        Self {
            path: tty_path(&slave),
            master,
            slave,
        }
    }
}

fn tty_path(slave: &File) -> PathBuf {
    let mut buf = [0u8; libc::PATH_MAX as usize];
    // SAFETY: slave is live and buf is writable for the supplied byte count.
    let rc = unsafe { libc::ttyname_r(slave.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len()) };
    assert_eq!(rc, 0);
    let path = CStr::from_bytes_until_nul(&buf).unwrap().to_bytes();
    OsStr::from_bytes(path).into()
}

pub fn read_reply(master: &mut File, reply: &mut [u8], deadline: Instant) {
    let mut received = 0;
    while received < reply.len() {
        assert!(
            Instant::now() < deadline,
            "received {received} of {} bytes",
            reply.len()
        );
        match master.read(&mut reply[received..]) {
            Ok(0) => panic!("unexpected EOF after {received} bytes"),
            Ok(n) => received += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => std::thread::sleep(RETRY),
            Err(e) => panic!("read failed after {received} bytes: {e}"),
        }
    }
}
