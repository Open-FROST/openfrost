//! Pure-Rust hardened Unix path validation, `0700`/`0600` open checks and root-identity helpers.

#![forbid(unsafe_code)]

use std::fs::{self, DirBuilder, File, Metadata, OpenOptions, TryLockError};
use std::io::{self, ErrorKind};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use crate::erase_record::read_erase_record;
use crate::fs_unix::{current_uid, fchmod_mode, set_fd_mode};
use crate::layout::{
    is_hex_state_dir, KEYRING_FILE, KEYRING_TEMP_FILE, STATE_FILE, STATE_TEMP_FILE,
};
use crate::StorageError;

/// The only mode that a wallet folder or one of its state folders keeps.
const PRIVATE_DIR_MODE: u32 = 0o700;
/// The mode of every file that the wallet writes.
const PRIVATE_FILE_MODE: u32 = 0o600;
/// The permission bits of a mode, without the file type and the special bits.
const PERMISSION_BITS: u32 = 0o777;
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

/// Creates a new directory with mode exactly `0o700`. The umask can clear bits of the `mkdir`
/// mode. A directory without its read bit can't be opened, so the mode comes from the path. The
/// check after the change refuses a symlink or another mode in the directory's place.
pub(crate) fn create_dir_0700(path: &Path) -> io::Result<()> {
    validate_no_follow_path(path)?;
    crate::fault::point("mkdir")?;
    DirBuilder::new().mode(PRIVATE_DIR_MODE).create(path)?;
    fs::set_permissions(path, fs::Permissions::from_mode(PRIVATE_DIR_MODE))?;
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_dir() || meta.mode() & PERMISSION_BITS != PRIVATE_DIR_MODE {
        return Err(io::Error::from(ErrorKind::PermissionDenied));
    }
    Ok(())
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

/// Creates a brand-new mode `0o600` regular file with `create_new(true)` and `O_NOFOLLOW | O_NONBLOCK`.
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
    // The umask can clear the owner's read bit, and the next session must read the file.
    set_fd_mode(&file, PRIVATE_FILE_MODE as libc::mode_t)?;
    let meta = file.metadata()?;
    ensure_owned_single_file(&meta, true)?;
    if meta.mode() & PERMISSION_BITS != PRIVATE_FILE_MODE {
        return Err(io::Error::from(ErrorKind::PermissionDenied));
    }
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

/// Refuses a directory that holds an erase record, a keyring or an unknown entry. It accepts the
/// leftovers of an interrupted create, which `ofw_keyslot::start` then sweeps under the lock.
pub(crate) fn ensure_dir_empty(canon: &Path) -> Result<(), StorageError> {
    if read_erase_record(canon)? {
        return Err(StorageError::ErasePending);
    }
    if fs::symlink_metadata(canon.join(KEYRING_FILE)).is_ok() {
        return Err(StorageError::AlreadyExists);
    }
    let io = |e: io::Error| StorageError::Io("create_dir", e.kind());
    if !holds_only(canon, is_creation_leftover).map_err(io)? {
        return Err(StorageError::Io("create_dir", ErrorKind::DirectoryNotEmpty));
    }
    Ok(())
}

/// The sweep needs the owner's read and write bits on each file that the sweep wipes.
const OWNER_RW: u32 = 0o600;

/// The sweep needs the owner's read, write and search bits on a state directory.
const OWNER_RWX: u32 = 0o700;

/// Reports whether every entry of `dir` passes `allowed`.
fn holds_only(dir: &Path, allowed: fn(&fs::DirEntry) -> io::Result<bool>) -> io::Result<bool> {
    for entry in fs::read_dir(dir)? {
        if !allowed(&entry?)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Reports whether an entry is one that a create interrupted before its first commit leaves, and
/// that `ofw_keyslot::start`'s sweep can clean. The sweep unlinks `keyring.tmp`. It opens a state
/// directory, wipes the directory's files and unlinks the files.
fn is_creation_leftover(entry: &fs::DirEntry) -> io::Result<bool> {
    let meta = entry.metadata()?;
    Ok(match entry.file_name().to_str() {
        Some(KEYRING_TEMP_FILE) => !meta.is_dir(),
        Some(name) if is_hex_state_dir(name) && meta.is_dir() => {
            owner_may(&meta, OWNER_RWX) && holds_only(&entry.path(), is_state_file)?
        }
        _ => false,
    })
}

/// Reports whether an entry of a state directory is a `state` or `state.tmp` that the sweep can
/// clean. The sweep unlinks a symlink or a hard link without a wipe. It wipes a single-link file
/// that this user owns and may read and write. A hard link needs the same access, because its
/// other link can be the directory's other entry. Once the sweep unlinks that entry, the sweep
/// wipes the remaining single link.
fn is_state_file(entry: &fs::DirEntry) -> io::Result<bool> {
    let name = entry.file_name();
    if name != STATE_FILE && name != STATE_TEMP_FILE {
        return Ok(false);
    }
    let meta = entry.metadata()?;
    let kind = meta.file_type();
    Ok(kind.is_symlink() || (kind.is_file() && owner_may(&meta, OWNER_RW)))
}

/// Reports whether this user owns an entry and holds every permission bit of `bits`.
fn owner_may(meta: &Metadata, bits: u32) -> bool {
    meta.uid() == current_uid() && meta.mode() & bits == bits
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
