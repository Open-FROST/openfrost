//! Minimal Unix libc FFI shims (`geteuid`, `fchmod`, `openat`, `unlinkat`, macOS `fsetxattr`).

use std::ffi::CString;
use std::fs::File;
use std::io::{self, ErrorKind};

#[cfg(unix)]
use std::os::fd::{AsRawFd, FromRawFd};
#[cfg(unix)]
use std::os::unix::fs::MetadataExt;

use crate::fs_open::{ensure_owned_dir, ensure_owned_single_file};

/// Returns the calling process's effective Unix user ID.
#[cfg(unix)]
pub(crate) fn current_uid() -> u32 {
    // SAFETY: `geteuid(2)` takes no arguments, has no preconditions and cannot fail.
    unsafe { libc::geteuid() }
}

/// Sets the permission bits of an owned open directory descriptor to `mode`.
#[cfg(unix)]
pub(crate) fn fchmod_mode(dir: &File, mode: libc::mode_t) -> io::Result<()> {
    crate::fault::point("fchmod")?;
    set_fd_mode(dir, mode)
}

/// Sets the permission bits of an open descriptor to `mode`, without a fault point. The caller's
/// own point covers the call.
#[cfg(unix)]
pub(crate) fn set_fd_mode(file: &File, mode: libc::mode_t) -> io::Result<()> {
    // SAFETY: `file.as_raw_fd()` is a live open descriptor owned by `file`.
    let rc = unsafe { libc::fchmod(file.as_raw_fd(), mode) };
    if rc == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(unix)]
fn c_component(name: &str) -> io::Result<CString> {
    if name.is_empty() || name == "." || name == ".." || name.contains('/') {
        return Err(io::Error::from(ErrorKind::InvalidInput));
    }
    CString::new(name).map_err(|_| io::Error::from(ErrorKind::InvalidInput))
}

/// Opens `name` under `dir_fd` with `flags | O_CLOEXEC`, so that a child process spawned by the app
/// never inherits a wallet descriptor.
#[cfg(unix)]
fn openat_file(dir_fd: &File, name: &CString, flags: libc::c_int) -> io::Result<File> {
    let flags = flags | libc::O_CLOEXEC;
    // SAFETY: `dir_fd` is a valid open directory FD and `name` is a NUL-terminated component.
    let fd = unsafe { libc::openat(dir_fd.as_raw_fd(), name.as_ptr(), flags) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `openat` returned a fresh owned descriptor `fd >= 0`.
    Ok(unsafe { File::from_raw_fd(fd) })
}

/// Opens an owned child directory relative to `dir_fd` with `O_DIRECTORY | O_NOFOLLOW | O_NONBLOCK`.
#[cfg(unix)]
pub(crate) fn open_dir_at(dir_fd: &File, name: &str) -> io::Result<File> {
    let cname = c_component(name)?;
    let flags = libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_NONBLOCK;
    let file = openat_file(dir_fd, &cname, flags)?;
    ensure_owned_dir(&file.metadata()?, false)?;
    Ok(file)
}

/// Opens an owned single-link child file under `dir_fd` for zero-wiping. Returns `Ok(None)` when
/// the entry is absent, a symlink, a hard link or not a regular file. The caller then unlinks the
/// entry and never opens a shared target. The check runs before any open, because an open can
/// fail on a socket or on a link that this user may not read.
#[cfg(unix)]
pub(crate) fn open_file_write_at(dir_fd: &File, name: &str) -> io::Result<Option<(File, u64)>> {
    let cname = c_component(name)?;
    let Some(st) = stat_at(dir_fd, &cname)? else {
        return Ok(None);
    };
    if st.st_mode & libc::S_IFMT != libc::S_IFREG || st.st_nlink != 1 {
        return Ok(None);
    }
    if st.st_uid != current_uid() {
        return Err(io::Error::from(ErrorKind::PermissionDenied));
    }
    let wr_flags = libc::O_WRONLY | libc::O_NOFOLLOW | libc::O_NONBLOCK;
    let wr = openat_file(dir_fd, &cname, wr_flags)?;
    let wmeta = wr.metadata()?;
    // A wallet file lives on its directory's device, so the pair names the entry that `stat_at`
    // read. Any other file in its place now differs in one of the two values.
    let stated = (dir_fd.metadata()?.dev(), st.st_ino);
    if ensure_owned_single_file(&wmeta, false)? != stated {
        return Err(io::Error::from(ErrorKind::InvalidInput));
    }
    Ok(Some((wr, wmeta.len())))
}

/// Reads the status of `name` under `dir_fd` without following a symlink. Returns `None` when
/// the entry is absent.
#[cfg(unix)]
fn stat_at(dir_fd: &File, name: &CString) -> io::Result<Option<libc::stat>> {
    let mut st = std::mem::MaybeUninit::<libc::stat>::uninit();
    let flags = libc::AT_SYMLINK_NOFOLLOW;
    // SAFETY: `dir_fd` is a valid open directory FD, `name` is a NUL-terminated component, and
    // `st` points to writable storage for one `stat`.
    let rc = unsafe { libc::fstatat(dir_fd.as_raw_fd(), name.as_ptr(), st.as_mut_ptr(), flags) };
    if rc != 0 {
        let err = io::Error::last_os_error();
        return if err.kind() == ErrorKind::NotFound {
            Ok(None)
        } else {
            Err(err)
        };
    }
    // SAFETY: `fstatat` returned 0, so the call filled `st`.
    Ok(Some(unsafe { st.assume_init() }))
}

/// Unlinks a file or empty directory directly under `dir_fd`, treating `ENOENT` as already gone.
#[cfg(unix)]
pub(crate) fn unlink_at(dir_fd: &File, name: &str, remove_dir: bool) -> io::Result<()> {
    let cname = c_component(name)?;
    crate::fault::point(if remove_dir { "rmdir" } else { "unlink" })?;
    let flags = if remove_dir { libc::AT_REMOVEDIR } else { 0 };
    // SAFETY: `dir_fd` is a valid open directory FD and `cname` is a NUL-terminated component.
    if unsafe { libc::unlinkat(dir_fd.as_raw_fd(), cname.as_ptr(), flags) } == 0 {
        return Ok(());
    }
    let err = io::Error::last_os_error();
    if err.kind() == ErrorKind::NotFound {
        Ok(())
    } else {
        Err(err)
    }
}

/// The extended attribute that excludes an item from macOS Time Machine backups.
#[cfg(target_os = "macos")]
const TIME_MACHINE_EXCLUSION: &std::ffi::CStr = c"com.apple.metadata:com_apple_backup_excludeItem";

/// Sets macOS's sticky Time Machine backup exclusion extended attribute on an open directory FD.
/// Returns whether the attribute is new. An attribute that exists gets the sticky value too.
#[cfg(target_os = "macos")]
pub(crate) fn exclude_from_time_machine_fd(dir: &File) -> io::Result<bool> {
    match set_time_machine_exclusion(dir, libc::XATTR_CREATE) {
        Ok(()) => Ok(true),
        Err(err) if err.raw_os_error() == Some(libc::EEXIST) => {
            set_time_machine_exclusion(dir, 0).map(|()| false)
        }
        Err(err) => Err(err),
    }
}

/// Writes the sticky exclusion value with the `fsetxattr` `options`. Each write has its own
/// fault point, so a test can fail the update of an attribute that exists.
#[cfg(target_os = "macos")]
fn set_time_machine_exclusion(dir: &File, options: libc::c_int) -> io::Result<()> {
    crate::fault::point("setxattr")?;
    const NAME: &std::ffi::CStr = TIME_MACHINE_EXCLUSION;
    const VALUE: &[u8] = b"bplist00_\x10\x11com.apple.backupd\x08\
        \0\0\0\0\0\0\x01\x01\0\0\0\0\0\0\0\x01\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\x1c";
    // SAFETY: `dir.as_raw_fd()` is an open directory descriptor, `NAME` is NUL-terminated and
    // `VALUE` is readable for `VALUE.len()` bytes.
    let rc = unsafe {
        libc::fsetxattr(
            dir.as_raw_fd(),
            NAME.as_ptr(),
            VALUE.as_ptr().cast(),
            VALUE.len(),
            0,
            options,
        )
    };
    if rc == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Numbers the call on non-macOS targets where Time Machine does not exist. Reports a new
/// attribute, so that undo numbers the same calls as on macOS.
#[cfg(not(target_os = "macos"))]
pub(crate) fn exclude_from_time_machine_fd(_dir: &File) -> io::Result<bool> {
    crate::fault::point("setxattr").map(|()| true)
}

/// Reports whether an open directory FD carries the Time Machine exclusion attribute in tests. A
/// failed query other than a missing attribute returns an error.
#[cfg(all(test, target_os = "macos"))]
pub(crate) fn has_time_machine_exclusion_fd(dir: &File) -> io::Result<bool> {
    crate::fault::point("getxattr")?;
    // SAFETY: `dir.as_raw_fd()` is an open descriptor and the name is NUL-terminated. A null
    // buffer of size 0 asks only for the attribute's length, so nothing is written.
    let len = unsafe {
        libc::fgetxattr(
            dir.as_raw_fd(),
            TIME_MACHINE_EXCLUSION.as_ptr(),
            std::ptr::null_mut(),
            0,
            0,
            0,
        )
    };
    let err = io::Error::last_os_error();
    match len {
        0.. => Ok(true),
        _ if err.raw_os_error() == Some(libc::ENOATTR) => Ok(false),
        _ => Err(err),
    }
}

/// Reports `false` in tests on non-macOS targets where Time Machine does not exist.
#[cfg(all(test, not(target_os = "macos")))]
pub(crate) fn has_time_machine_exclusion_fd(_dir: &File) -> io::Result<bool> {
    crate::fault::point("getxattr").map(|()| false)
}

/// Removes the Time Machine exclusion attribute from an open directory FD, if present.
#[cfg(target_os = "macos")]
pub(crate) fn remove_time_machine_exclusion_fd(dir: &File) -> io::Result<()> {
    crate::fault::point("removexattr")?;
    // SAFETY: `dir.as_raw_fd()` is an open descriptor and the name is NUL-terminated.
    let rc = unsafe { libc::fremovexattr(dir.as_raw_fd(), TIME_MACHINE_EXCLUSION.as_ptr(), 0) };
    let err = io::Error::last_os_error();
    match rc {
        0 => Ok(()),
        _ if err.raw_os_error() == Some(libc::ENOATTR) => Ok(()),
        _ => Err(err),
    }
}

/// No-op on non-macOS targets where Time Machine does not exist.
#[cfg(not(target_os = "macos"))]
pub(crate) fn remove_time_machine_exclusion_fd(_dir: &File) -> io::Result<()> {
    crate::fault::point("removexattr")
}

/// Reads the Time Machine exclusion extended attribute from an open directory FD in macOS tests.
#[cfg(all(test, target_os = "macos"))]
pub(crate) fn read_time_machine_xattr(dir: &File) -> io::Result<Vec<u8>> {
    const NAME: &std::ffi::CStr = TIME_MACHINE_EXCLUSION;
    let mut buf = vec![0u8; 256];
    // SAFETY: `dir.as_raw_fd()` is an open descriptor, `NAME` is NUL-terminated and `buf` holds
    // `buf.len()` writable bytes.
    let len = unsafe {
        libc::fgetxattr(
            dir.as_raw_fd(),
            NAME.as_ptr(),
            buf.as_mut_ptr().cast(),
            buf.len(),
            0,
            0,
        )
    };
    if len < 0 {
        return Err(io::Error::last_os_error());
    }
    buf.truncate(usize::try_from(len).unwrap_or(0));
    Ok(buf)
}

/// Reports whether an open descriptor carries `FD_CLOEXEC`, for tests.
#[cfg(all(test, unix))]
pub(crate) fn is_close_on_exec(file: &File) -> io::Result<bool> {
    // SAFETY: `file.as_raw_fd()` is a live descriptor owned by `file`, and `F_GETFD` takes no
    // further argument and only reads descriptor flags.
    let flags = unsafe { libc::fcntl(file.as_raw_fd(), libc::F_GETFD) };
    if flags < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(flags & libc::FD_CLOEXEC != 0)
}
