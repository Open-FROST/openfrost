//! Pure-Rust hardened Unix path validation, `0700`/`0600` open checks and root-identity helpers.

#![forbid(unsafe_code)]

use std::fmt;
use std::fs::{self, DirBuilder, File, Metadata, OpenOptions, TryLockError};
use std::io::{self, ErrorKind};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use crate::fs_unix::{current_uid, fchmod_mode};
use crate::StorageError;

mod empty_dir;
pub(crate) use empty_dir::ensure_dir_empty;

/// The only mode that a wallet folder or one of its state folders keeps.
const PRIVATE_DIR_MODE: u32 = 0o700;
/// The mode of every file that the wallet writes.
const PRIVATE_FILE_MODE: u32 = 0o600;
/// The permission and special bits of a mode, without the file type.
const MODE_BITS: u32 = 0o7777;
/// The owner's search bit, which every lookup inside a folder needs.
pub(crate) const OWNER_SEARCH: u32 = 0o100;
/// This check rejects an empty path, a NUL byte, a trailing `/` and a final `.` or `..` component.
/// `O_NOFOLLOW` and `lstat` then inspect the final path entry without resolving symlinks.
pub(crate) fn validate_no_follow_path(path: &Path) -> io::Result<()> {
    let bytes = path.as_os_str().as_bytes();
    if bytes.is_empty() || bytes.contains(&0) || bytes.ends_with(b"/") {
        return Err(io::Error::from(ErrorKind::InvalidInput));
    }
    let last = bytes.rsplit(|&b| b == b'/').next().unwrap_or(bytes);
    if last.is_empty() || last == b"." || last == b".." {
        return Err(io::Error::from(ErrorKind::InvalidInput));
    }
    Ok(())
}

/// Returns `(st_dev, st_ino)` for `meta`.
pub(crate) fn metadata_dev_ino(meta: &Metadata) -> (u64, u64) {
    (meta.dev(), meta.ino())
}

/// Marks the error of a new entry whose mode lacks an owner bit. Only the umask clears an owner
/// bit of a new entry.
#[derive(Debug)]
struct NarrowingUmask;

impl fmt::Display for NarrowingUmask {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the umask cleared an owner bit of a new entry")
    }
}

impl std::error::Error for NarrowingUmask {}

fn umask_error() -> io::Error {
    io::Error::new(ErrorKind::PermissionDenied, NarrowingUmask)
}

/// Reports whether `err` names a umask that cleared an owner bit of a new entry.
pub(crate) fn is_umask_error(err: &io::Error) -> bool {
    err.get_ref()
        .is_some_and(|inner| inner.is::<NarrowingUmask>())
}

/// Makes a directory with mode `0700` and returns the device and inode that `lstat` reads right
/// after. A directory without all owner bits goes again, and the call returns the umask error.
/// The lock later compares the pair with the opened folder, so create removes only a folder that
/// create made. POSIX has no call that makes and opens a directory at once.
pub(crate) fn make_dir(path: &Path) -> io::Result<(u64, u64)> {
    validate_no_follow_path(path)?;
    crate::fault::point("mkdir")?;
    DirBuilder::new().mode(PRIVATE_DIR_MODE).create(path)?;
    crate::fault::point("lstat")?;
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_dir() {
        return Err(io::Error::from(ErrorKind::InvalidInput));
    }
    let made = metadata_dev_ino(&meta);
    if meta.mode() & PRIVATE_DIR_MODE != PRIVATE_DIR_MODE {
        let _ = remove_made_dir(path, made);
        return Err(umask_error());
    }
    Ok(made)
}

/// Removes the empty folder at `path` when the folder still has the identity `made`, which create
/// read right after making the folder.
pub(crate) fn remove_made_dir(path: &Path, made: (u64, u64)) -> io::Result<()> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_dir() || metadata_dev_ino(&meta) != made {
        return Err(io::Error::from(ErrorKind::InvalidInput));
    }
    crate::fault::point("rmdir")?;
    fs::remove_dir(path)?;
    sync_parent_dir(path)
}

/// Flushes the parent directory entry of `path` to durable storage after create or remove.
pub(crate) fn sync_parent_dir(path: &Path) -> io::Result<()> {
    let parent = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    let dir = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NONBLOCK)
        .open(parent)?;
    crate::fs_atomic::sync(&dir)
}

pub(crate) fn ensure_owned_dir(meta: &Metadata, check_mode: bool) -> io::Result<(u64, u64)> {
    if !meta.file_type().is_dir() {
        return Err(io::Error::from(ErrorKind::InvalidInput));
    }
    if meta.uid() != current_uid() || (check_mode && (meta.mode() & 0o077) != 0) {
        return Err(io::Error::from(ErrorKind::PermissionDenied));
    }
    Ok(metadata_dev_ino(meta))
}

pub(crate) fn ensure_owned_single_file(
    meta: &Metadata,
    check_mode: bool,
) -> io::Result<(u64, u64)> {
    if !meta.file_type().is_file() || meta.nlink() != 1 {
        return Err(io::Error::from(ErrorKind::InvalidInput));
    }
    if meta.uid() != current_uid() || (check_mode && (meta.mode() & 0o077) != 0) {
        return Err(io::Error::from(ErrorKind::PermissionDenied));
    }
    Ok(metadata_dev_ino(meta))
}

fn open_dir_inner(path: &Path, check_mode: bool) -> io::Result<(File, (u64, u64))> {
    validate_no_follow_path(path)?;
    let expected = ensure_owned_dir(&fs::symlink_metadata(path)?, check_mode)?;
    let flags = libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_NONBLOCK;
    let file = match OpenOptions::new().read(true).custom_flags(flags).open(path) {
        Err(err) if err.kind() == ErrorKind::PermissionDenied && !check_mode => {
            open_dir_for_search(path, flags)?
        }
        opened => opened?,
    };
    let actual = ensure_owned_dir(&file.metadata()?, check_mode)?;
    if actual != expected {
        return Err(io::Error::from(ErrorKind::InvalidInput));
    }
    Ok((file, actual))
}

/// Opens a directory that the owner may search but not read. On macOS, `O_SEARCH` needs only
/// the search bit, and the descriptor still takes `flock`, `fstat` and `fchmod`.
#[cfg(target_os = "macos")]
fn open_dir_for_search(path: &Path, flags: libc::c_int) -> io::Result<File> {
    let flags = flags | libc::O_SEARCH;
    OpenOptions::new().read(true).custom_flags(flags).open(path)
}

/// Other systems open no descriptor for a directory without the owner's read bit.
#[cfg(not(target_os = "macos"))]
fn open_dir_for_search(_path: &Path, _flags: libc::c_int) -> io::Result<File> {
    Err(io::Error::from(ErrorKind::PermissionDenied))
}

/// Makes an absent directory with [`make_dir`], and opens the directory with
/// [`open_dir_hardened`].
pub(crate) fn open_or_make_dir(path: &Path) -> io::Result<File> {
    match fs::symlink_metadata(path) {
        Err(err) if err.kind() == ErrorKind::NotFound => drop(make_dir(path)?),
        Err(err) => return Err(err),
        Ok(_) => {}
    }
    Ok(open_dir_hardened(path)?.0)
}

/// Opens an existing `0700` owned directory with `O_DIRECTORY | O_NOFOLLOW | O_NONBLOCK`.
pub(crate) fn open_dir_hardened(path: &Path) -> io::Result<(File, (u64, u64))> {
    open_dir_inner(path, true)
}

/// Opens an existing owned directory during wallet creation before tightening permissions to `0700`.
pub(crate) fn open_dir_for_create(path: &Path) -> io::Result<(File, (u64, u64))> {
    open_dir_inner(path, false)
}

/// Verifies that `path`, if present, is a `0600` regular single-link file owned by the current UID.
pub(crate) fn check_regular_single_link(path: &Path) -> io::Result<Option<(u64, u64)>> {
    validate_no_follow_path(path)?;
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err),
    };
    ensure_owned_single_file(&meta, true).map(Some)
}

/// Opens an existing `0600` regular single-link file for reading with `O_NOFOLLOW | O_NONBLOCK`.
pub(crate) fn open_file_read_hardened(path: &Path) -> io::Result<File> {
    validate_no_follow_path(path)?;
    let expected = ensure_owned_single_file(&fs::symlink_metadata(path)?, true)?;
    let flags = libc::O_NOFOLLOW | libc::O_NONBLOCK;
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(flags)
        .open(path)?;
    let actual = ensure_owned_single_file(&file.metadata()?, true)?;
    if actual != expected {
        return Err(io::Error::from(ErrorKind::InvalidInput));
    }
    Ok(file)
}

/// Creates a brand-new mode `0o600` regular file with `create_new(true)` and `O_NOFOLLOW |
/// O_NONBLOCK`. A file without both owner bits returns the umask error before any write, and the
/// caller removes the empty file.
pub(crate) fn create_file_0600_new(path: &Path) -> io::Result<File> {
    validate_no_follow_path(path)?;
    crate::fault::point("create")?;
    let flags = libc::O_NOFOLLOW | libc::O_NONBLOCK;
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(PRIVATE_FILE_MODE)
        .custom_flags(flags)
        .open(path)?;
    let meta = file.metadata()?;
    if meta.mode() & PRIVATE_FILE_MODE != PRIVATE_FILE_MODE {
        return Err(umask_error());
    }
    ensure_owned_single_file(&meta, true)?;
    Ok(file)
}

pub(crate) fn lock_dir_exclusive(dir: &File) -> Result<(), StorageError> {
    crate::fault::point("flock").map_err(|e| StorageError::Io("lock", e.kind()))?;
    match dir.try_lock() {
        Ok(()) => Ok(()),
        Err(TryLockError::WouldBlock) => Err(StorageError::InUse),
        Err(TryLockError::Error(err)) => Err(StorageError::Io("lock", err.kind())),
    }
}

pub(crate) fn anchor_canonical_path(
    path: &Path,
    expected: (u64, u64),
) -> Result<PathBuf, StorageError> {
    let canon = fs::canonicalize(path).map_err(|e| StorageError::Io("canonicalize", e.kind()))?;
    let meta =
        fs::symlink_metadata(&canon).map_err(|e| StorageError::Io("canonicalize", e.kind()))?;
    if !meta.file_type().is_dir() || metadata_dev_ino(&meta) != expected {
        return Err(StorageError::Io("canonicalize", ErrorKind::InvalidInput));
    }
    Ok(canon)
}

/// Reports whether a wallet folder's permission and special bits differ from `0700`.
pub(crate) fn mode_changed(meta: &Metadata) -> bool {
    meta.mode() & MODE_BITS != PRIVATE_DIR_MODE
}

/// Sets a directory's mode to exactly `0700` and checks the result. Create runs this call on
/// the folder that the user picked, and the repair runs the call after the user's consent.
pub(crate) fn tighten_dir_mode(dir: &File) -> Result<(), StorageError> {
    let io = |e: io::Error| StorageError::Io("chmod_dir", e.kind());
    if !mode_changed(&dir.metadata().map_err(io)?) {
        return Ok(());
    }
    fchmod_mode(dir, PRIVATE_DIR_MODE as libc::mode_t).map_err(io)?;
    let recheck = (crate::fault::point("fstat"))
        .and_then(|()| dir.metadata())
        .map_err(io)?;
    if mode_changed(&recheck) {
        return Err(StorageError::Io("chmod_dir", ErrorKind::PermissionDenied));
    }
    Ok(())
}
