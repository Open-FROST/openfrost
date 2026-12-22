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
/// The mode of every folder that the wallet makes.
#[cfg(unix)]
const PRIVATE_DIR_MODE: libc::mode_t = 0o700;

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

/// Reports whether `name` under `dir_fd` is an owned folder without all owner bits. Storage
/// changes no owner bit, so only a umask and a crash before the folder's check leave such a
/// folder. The folder is then still empty, and the caller removes the folder with `rmdir`.
#[cfg(unix)]
pub(crate) fn dir_lacks_owner_bits_at(dir_fd: &File, name: &str) -> io::Result<bool> {
    let cname = c_component(name)?;
    let Some(st) = stat_at(dir_fd, &cname)? else {
        return Ok(false);
    };
    let owned_dir = st.st_mode & libc::S_IFMT == libc::S_IFDIR && st.st_uid == current_uid();
    Ok(owned_dir && st.st_mode & PRIVATE_DIR_MODE != PRIVATE_DIR_MODE)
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
/// fail on a socket or on a link that this user may not read. An empty file without the owner's
/// write bit returns `Ok(None)` too, and a written one is refused.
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
    // Storage changes no owner bit. Only a umask and a crash before the file's check leave a file
    // without the owner's write bit, and the file is then still empty.
    if st.st_mode & OWNER_WRITE == 0 {
        return match st.st_size {
            0 => Ok(None),
            _ => Err(io::Error::from(ErrorKind::PermissionDenied)),
        };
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

/// A dangling link also counts as a surviving entry during restore.
pub(crate) fn entry_exists_at(dir_fd: &File, name: &str) -> io::Result<bool> {
    Ok(stat_at(dir_fd, &c_component(name)?)?.is_some())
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
    crate::fault::point_on(if remove_dir { "rmdir" } else { "unlink" }, dir_fd, name)?;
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
