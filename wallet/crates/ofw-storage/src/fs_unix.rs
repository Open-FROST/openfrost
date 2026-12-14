//! Minimal Unix libc FFI shims (`geteuid`, `fchmod`, `openat`, `unlinkat`, macOS `fsetxattr`).

use std::ffi::CString;
use std::fs::File;
use std::io::{self, ErrorKind};

#[cfg(unix)]
use std::os::fd::{AsRawFd, FromRawFd};
#[cfg(unix)]
use std::os::unix::fs::MetadataExt;

use crate::fs_open::{ensure_owned_dir, ensure_owned_single_file};

mod time_machine;
pub(crate) use time_machine::*;

/// Returns the calling process's effective Unix user ID.
#[cfg(unix)]
pub(crate) fn current_uid() -> u32 {
    // SAFETY: `geteuid(2)` takes no arguments, has no preconditions and cannot fail.
    unsafe { libc::geteuid() }
}

/// The owner's write bit, which the wipe of a file needs.
#[cfg(unix)]
const OWNER_WRITE: libc::mode_t = 0o200;
/// The mode of every file that the wallet writes.
#[cfg(unix)]
const PRIVATE_FILE_MODE: libc::mode_t = 0o600;
/// The mode of every folder that the wallet makes.
#[cfg(unix)]
const PRIVATE_DIR_MODE: libc::mode_t = 0o700;
/// The permission and special bits of a mode.
#[cfg(unix)]
const MODE_BITS: libc::mode_t = 0o7777;

/// Sets the permission bits of an owned open descriptor to `mode`.
#[cfg(unix)]
pub(crate) fn fchmod_mode(file: &File, mode: libc::mode_t) -> io::Result<()> {
    crate::fault::point("fchmod")?;
    // SAFETY: `file.as_raw_fd()` is a live open descriptor owned by `file`.
    let rc = unsafe { libc::fchmod(file.as_raw_fd(), mode) };
    if rc == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Sets the mode of the entry `name` under the locked `dir_fd` without following a symlink.
#[cfg(unix)]
fn chmod_at(dir_fd: &File, name: &CString, mode: libc::mode_t) -> io::Result<()> {
    crate::fault::point("fchmod")?;
    let flags = libc::AT_SYMLINK_NOFOLLOW;
    // SAFETY: `dir_fd` is a valid open directory FD and `name` is a NUL-terminated component.
    let rc = unsafe { libc::fchmodat(dir_fd.as_raw_fd(), name.as_ptr(), mode, flags) };
    if rc == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Gives the owned folder `name` under the locked `dir_fd` the mode `0700` when its mode differs.
/// The umask can clear bits of a new folder's mode, and a crash can come before the fix. An
/// absent entry, another user's entry and an entry of another kind keep their modes.
#[cfg(unix)]
pub(crate) fn make_private_dir_at(dir_fd: &File, name: &str) -> io::Result<()> {
    let cname = c_component(name)?;
    let Some(st) = stat_at(dir_fd, &cname)? else {
        return Ok(());
    };
    let owned_dir = st.st_mode & libc::S_IFMT == libc::S_IFDIR && st.st_uid == current_uid();
    if !owned_dir || st.st_mode & MODE_BITS == PRIVATE_DIR_MODE {
        return Ok(());
    }
    chmod_at(dir_fd, &cname, PRIVATE_DIR_MODE)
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

/// Opens an owned single-link child file under `dir_fd` for zero-wiping, and gives the file the
/// owner's write bit when the bit is missing. Returns `Ok(None)` when the entry is absent, a
/// symlink, a hard link or not a regular file. The caller then unlinks the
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
    // A crash between a file's create and its mode fix can leave the file without the owner's
    // write bit. The file has a single link, so the change touches no other entry.
    if st.st_mode & OWNER_WRITE == 0 {
        chmod_at(dir_fd, &cname, PRIVATE_FILE_MODE)?;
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
/// the entry is absent. The status decides how a wipe treats the entry, so the read is numbered.
#[cfg(unix)]
fn stat_at(dir_fd: &File, name: &CString) -> io::Result<Option<libc::stat>> {
    crate::fault::point("fstatat")?;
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
    crate::fault::point_on(if remove_dir { "rmdir" } else { "unlink" }, name)?;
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
