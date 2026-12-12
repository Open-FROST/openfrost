//! Bounded reads, atomic file replacement and `(dev, ino)`-verified zero-wiping directory erase.

#![forbid(unsafe_code)]

use std::fs::{self, File};
use std::io::{self, ErrorKind, Read, Write};
use std::os::unix::fs::MetadataExt;
use std::path::Path;

use ofw_keyslot::STATE_DIR_PREFIX;

use crate::fs_open::{
    check_regular_single_link, create_file_0600_new, metadata_dev_ino, open_dir_hardened,
    open_file_read_hardened, open_file_write_hardened, validate_no_follow_path,
};
use crate::fs_unix::{current_uid, open_dir_at, open_file_write_at, unlink_at};

/// Maximum recursion depth allowed during verified state-directory erasure.
const MAX_ERASE_DEPTH: u8 = 4;

/// Chunk size used when zero-wiping files before unlinking.
const WIPE_CHUNK_LEN: usize = 8192;

/// Upper bound on bytes overwritten during zero-wiping (above `MAX_SEALED_FILE_BYTES`).
const MAX_WIPE_BYTES: u64 = 32 * 1024 * 1024;

/// Failure classification distinguishing untouched disk from uncertain post-rename directory sync.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AtomicWriteError {
    /// Failure occurred before or during rename, leaving the previous target intact.
    PreRename(ErrorKind),
    /// Rename succeeded, then post-rename directory `sync_all` failed.
    PostRename(ErrorKind),
}

/// Reads up to `cap` bytes from a `0600` regular single-link file, or `Ok(None)` when absent.
pub(crate) fn read_capped(path: &Path, cap: usize) -> Result<Option<Vec<u8>>, ErrorKind> {
    let file = match open_file_read_hardened(path) {
        Ok(file) => file,
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err.kind()),
    };
    let mut buf = Vec::new();
    file.take(cap as u64)
        .read_to_end(&mut buf)
        .map_err(|err| err.kind())?;
    Ok(Some(buf))
}

/// Atomically writes `bytes` to `temp` (mode `0600`), syncs file and dir, renames and syncs dir.
pub(crate) fn write_atomic(
    dir_fd: &File,
    target: &Path,
    temp: &Path,
    bytes: &[u8],
) -> Result<(), AtomicWriteError> {
    write_atomic_with_syncs(dir_fd, target, temp, bytes, File::sync_all, File::sync_all)
}

/// Runs atomic replacement with injectable pre-rename and post-rename directory sync hooks.
pub(crate) fn write_atomic_with_syncs(
    dir_fd: &File,
    target: &Path,
    temp: &Path,
    bytes: &[u8],
    pre_sync: impl FnOnce(&File) -> io::Result<()>,
    post_sync: impl FnOnce(&File) -> io::Result<()>,
) -> Result<(), AtomicWriteError> {
    check_regular_single_link(target).map_err(|e| AtomicWriteError::PreRename(e.kind()))?;
    remove_entry_no_follow(temp).map_err(|e| AtomicWriteError::PreRename(e.kind()))?;
    write_temp_and_sync(temp, bytes).map_err(|e| {
        let _ = fs::remove_file(temp);
        AtomicWriteError::PreRename(e.kind())
    })?;
    if let Err(err) = pre_sync(dir_fd) {
        let _ = fs::remove_file(temp);
        return Err(AtomicWriteError::PreRename(err.kind()));
    }
    if let Err(err) = fs::rename(temp, target) {
        let _ = fs::remove_file(temp);
        return Err(AtomicWriteError::PreRename(err.kind()));
    }
    post_sync(dir_fd).map_err(|err| AtomicWriteError::PostRename(err.kind()))
}

/// Creates a new `0600` temp file, writes `bytes` and calls `sync_all`.
pub(crate) fn write_temp_and_sync(temp: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = create_file_0600_new(temp)?;
    file.write_all(bytes)?;
    file.sync_all()
}

/// Overwrites an open file descriptor with up to `MAX_WIPE_BYTES` zero bytes and calls `sync_all`.
fn zero_wipe_fd(mut file: File, len: u64) -> io::Result<()> {
    let zeros = [0u8; WIPE_CHUNK_LEN];
    let mut remaining = len.min(MAX_WIPE_BYTES);
    while remaining > 0 {
        let chunk = usize::try_from(remaining.min(WIPE_CHUNK_LEN as u64)).unwrap_or(WIPE_CHUNK_LEN);
        file.write_all(&zeros[..chunk])?;
        remaining -= chunk as u64;
    }
    file.sync_all()
}

/// Overwrites an owned single-link regular file with zeros and syncs before unlinking.
pub(crate) fn zero_wipe_file(path: &Path) -> io::Result<()> {
    let (file, len) = open_file_write_hardened(path)?;
    zero_wipe_fd(file, len)
}

/// Zero-wipes a single-link owned regular child under `dir_fd` (propagating errors) and unlinks it.
pub(crate) fn wipe_and_unlink_at(dir_fd: &File, name: &str) -> io::Result<()> {
    if let Some((file, len)) = open_file_write_at(dir_fd, name)? {
        zero_wipe_fd(file, len)?;
    }
    unlink_at(dir_fd, name, false)
}

/// Reports whether `name` is an exact `state-<16 hex>` generation directory name.
pub(crate) fn is_hex_state_dir(name: &str) -> bool {
    name.strip_prefix(STATE_DIR_PREFIX)
        .is_some_and(|hex| hex.len() == 16 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// Erases only allowlisted wallet files (`keyring`, `keyring.tmp`, `state-*/{state,state.tmp}`)
/// via `*at` descriptors anchored to the locked `root_fd`.
pub(crate) fn erase_wallet_dir_entries(root_path: &Path, root_fd: &File) -> io::Result<()> {
    let mut state_dirs = Vec::new();
    for entry in fs::read_dir(root_path)? {
        if let Some(name) = entry?.file_name().to_str() {
            if is_hex_state_dir(name) {
                state_dirs.push(name.to_owned());
            }
        }
    }
    state_dirs.sort();
    for name in &state_dirs {
        let state_fd = open_dir_at(root_fd, name)?;
        wipe_and_unlink_at(&state_fd, "state")?;
        wipe_and_unlink_at(&state_fd, "state.tmp")?;
        state_fd.sync_all()?;
        drop(state_fd);
        unlink_at(root_fd, name, true)?;
    }
    wipe_and_unlink_at(root_fd, "keyring.tmp")?;
    wipe_and_unlink_at(root_fd, "keyring")?;
    root_fd.sync_all()
}

/// Removes a file, symlink, special entry or directory without following symlinks.
pub(crate) fn remove_entry_no_follow(path: &Path) -> io::Result<()> {
    validate_no_follow_path(path)?;
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(err),
    };
    if meta.file_type().is_dir() {
        erase_dir_verified(path, Some(metadata_dev_ino(&meta)), 0)
    } else {
        remove_file_if_present(path)
    }
}

fn remove_file_if_present(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(()),
        Err(err) => Err(err),
    }
}

/// Zero-wipes single-link files and recursively removes `dir_path` after verifying `(dev, ino)`.
pub(crate) fn erase_dir_verified(
    dir_path: &Path,
    expected_dev_ino: Option<(u64, u64)>,
    depth: u8,
) -> io::Result<()> {
    if depth > MAX_ERASE_DEPTH {
        return Err(io::Error::from(ErrorKind::InvalidInput));
    }
    let (dir_fd, actual) = open_dir_hardened(dir_path)?;
    if let Some(expected) = expected_dev_ino {
        if actual != expected {
            return Err(io::Error::from(ErrorKind::InvalidInput));
        }
    }
    clear_dir_entries(dir_path, depth)?;
    dir_fd.sync_all()?;
    drop(dir_fd);
    let final_meta = fs::symlink_metadata(dir_path)?;
    if !final_meta.file_type().is_dir() || metadata_dev_ino(&final_meta) != actual {
        return Err(io::Error::from(ErrorKind::InvalidInput));
    }
    fs::remove_dir(dir_path)
}

/// Zero-wipes single-link owned files (propagating wipe errors) and removes entries inside `dir_path`.
pub(crate) fn clear_dir_entries(dir_path: &Path, depth: u8) -> io::Result<()> {
    for entry in fs::read_dir(dir_path)? {
        let child = entry?.path();
        let meta = match fs::symlink_metadata(&child) {
            Ok(meta) => meta,
            Err(err) if err.kind() == ErrorKind::NotFound => continue,
            Err(err) => return Err(err),
        };
        if meta.file_type().is_dir() {
            erase_dir_verified(&child, Some(metadata_dev_ino(&meta)), depth + 1)?;
        } else {
            if meta.file_type().is_file() && meta.nlink() == 1 {
                if meta.uid() != current_uid() {
                    return Err(io::Error::from(ErrorKind::PermissionDenied));
                }
                zero_wipe_file(&child)?;
            }
            remove_file_if_present(&child)?;
        }
    }
    Ok(())
}
