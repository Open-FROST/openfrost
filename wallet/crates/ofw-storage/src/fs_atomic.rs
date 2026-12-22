//! Bounded reads, atomic file replacement and descriptor-relative zero-wiping erase.

#![forbid(unsafe_code)]

use std::ffi::OsStr;
use std::fs::File;
use std::io::{self, ErrorKind, Read, Write};
use std::path::Path;

use ofw_keyslot::KEYRING_MAGIC;

use crate::fault;
use crate::fs_open::{
    check_regular_single_link, create_file_0600_new, is_umask_error, open_file_read_hardened,
};
use crate::fs_unix::{dir_lacks_owner_bits_at, open_dir_at, open_file_write_at, unlink_at};
use crate::layout::{
    is_hex_state_dir, ERASE_TEMP_FILE, KEYRING_FILE, KEYRING_TEMP_FILE, STATE_FILE, STATE_TEMP_FILE,
};

/// Chunk size used when zero-wiping files before unlinking.
const WIPE_CHUNK_LEN: usize = 8192;

/// Upper bound on bytes overwritten during zero-wiping (above `MAX_SEALED_FILE_BYTES`).
const MAX_WIPE_BYTES: u64 = 32 * 1024 * 1024;

/// Failure classification distinguishing untouched disk from uncertain post-rename directory sync.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AtomicWriteError {
    /// The umask cleared an owner bit of the temp file, which goes again. The target is intact.
    Umask,
    /// Failure occurred before or during rename, leaving the previous target intact.
    PreRename(ErrorKind),
    /// Rename succeeded, then post-rename directory `sync_all` failed.
    PostRename(ErrorKind),
}

/// Reads up to `cap` bytes from a `0600` regular single-link file, or `Ok(None)` when absent.
pub(crate) fn read_capped(path: &Path, cap: usize) -> Result<Option<Vec<u8>>, ErrorKind> {
    read_capped_with_file(path, cap).map(|read| read.map(|(_, bytes)| bytes))
}

/// Keep the descriptor so a recorded erase can sync the exact bytes it validated.
pub(crate) fn read_capped_with_file(
    path: &Path,
    cap: usize,
) -> Result<Option<(File, Vec<u8>)>, ErrorKind> {
    fault::point("read").map_err(|err| err.kind())?;
    let file = match open_file_read_hardened(path) {
        Ok(file) => file,
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err.kind()),
    };
    let mut buf = Vec::new();
    (&file)
        .take(cap as u64)
        .read_to_end(&mut buf)
        .map_err(|err| err.kind())?;
    Ok(Some((file, buf)))
}

/// Atomically writes `bytes` to `temp` (mode `0600`), syncs file and dir, renames and syncs dir.
pub(crate) fn write_atomic(
    dir_fd: &File,
    target: &Path,
    temp: &Path,
    bytes: &[u8],
) -> Result<(), AtomicWriteError> {
    write_atomic_with_syncs(dir_fd, target, temp, bytes, sync, sync)
}

/// Runs atomic replacement with injectable pre-rename and post-rename directory sync hooks.
///
/// `dir_fd` must be the open parent directory of `target` and `temp`.
pub(crate) fn write_atomic_with_syncs(
    dir_fd: &File,
    target: &Path,
    temp: &Path,
    bytes: &[u8],
    pre_sync: impl FnOnce(&File) -> io::Result<()>,
    post_sync: impl FnOnce(&File) -> io::Result<()>,
) -> Result<(), AtomicWriteError> {
    let pre = |e: io::Error| match is_umask_error(&e) {
        true => AtomicWriteError::Umask,
        false => AtomicWriteError::PreRename(e.kind()),
    };
    let temp_name = entry_name(temp).map_err(pre)?;
    check_regular_single_link(target).map_err(pre)?;
    unlink_at(dir_fd, temp_name, false).map_err(pre)?;
    let staged = write_temp_and_sync(temp, bytes).and_then(|()| pre_sync(dir_fd));
    if let Err(err) = staged.and_then(|()| rename(temp, target)) {
        let _ = unlink_at(dir_fd, temp_name, false);
        return Err(pre(err));
    }
    post_sync(dir_fd).map_err(|err| AtomicWriteError::PostRename(err.kind()))
}

fn entry_name(path: &Path) -> io::Result<&str> {
    path.file_name()
        .and_then(OsStr::to_str)
        .ok_or_else(|| io::Error::from(ErrorKind::InvalidInput))
}

/// Creates a new `0600` temp file, writes `bytes` and calls `sync_all`.
pub(crate) fn write_temp_and_sync(temp: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = create_file_0600_new(temp)?;
    fault::change("write", &file, false)?;
    file.write_all(bytes)?;
    sync(&file)
}

/// Syncs `file` to stable storage.
pub(crate) fn sync(file: &File) -> io::Result<()> {
    #[cfg(test)]
    fault::plan::hit("sync", false, Some(file))?;
    file.sync_all()
}

/// Renames `from` over `to`.
pub(crate) fn rename(from: &Path, to: &Path) -> io::Result<()> {
    fault::point("rename")?;
    std::fs::rename(from, to)
}

/// Writes `remaining` zero bytes to `file` in `WIPE_CHUNK_LEN` chunks and calls `sync_all`. Each
/// chunk write is one numbered call.
fn write_zero_chunks_and_sync(file: &mut File, mut remaining: u64) -> io::Result<()> {
    let zeros = [0u8; WIPE_CHUNK_LEN];
    while remaining > 0 {
        let chunk = usize::try_from(remaining.min(WIPE_CHUNK_LEN as u64)).unwrap_or(WIPE_CHUNK_LEN);
        fault::change("wipe", file, false)?;
        file.write_all(&zeros[..chunk])?;
        remaining -= chunk as u64;
    }
    sync(file)
}

/// Overwrites an open file descriptor with up to `MAX_WIPE_BYTES` zero bytes and calls `sync_all`.
fn zero_wipe_fd(mut file: File, len: u64) -> io::Result<()> {
    write_zero_chunks_and_sync(&mut file, len.min(MAX_WIPE_BYTES))
}

/// Overwrites a keyring descriptor by zeroing and syncing the magic before wiping the remaining
/// bytes. Because writes before `fsync` can tear within the magic, syncing the
/// magic first ensures later sectors never persist zeroed while `OFKR` stays intact.
fn zero_wipe_keyring_fd(mut file: File, len: u64) -> io::Result<()> {
    let total = len.min(MAX_WIPE_BYTES);
    let head = total.min(KEYRING_MAGIC.len() as u64);
    if head == 0 {
        return sync(&file);
    }
    let zeros = [0u8; KEYRING_MAGIC.len()];
    let head_len = usize::try_from(head).unwrap_or(KEYRING_MAGIC.len());
    fault::change("wipe", &file, false)?;
    file.write_all(&zeros[..head_len])?;
    sync(&file)?;
    let rest = total - head;
    if rest > 0 {
        write_zero_chunks_and_sync(&mut file, rest)?;
    }
    Ok(())
}

/// Zero-wipes a keyring file magic-first, syncing the magic before wiping the remaining bytes,
/// then unlinks the file without following a symlink.
fn wipe_keyring_and_unlink_at(dir_fd: &File, name: &str) -> io::Result<()> {
    if let Some((file, len)) = open_file_write_at(dir_fd, name)? {
        zero_wipe_keyring_fd(file, len)?;
    }
    unlink_at(dir_fd, name, false)
}

/// Zero-wipes a single-link owned regular child under `dir_fd` (propagating errors), then unlinks
/// the child without following a symlink or descending into a directory.
pub(crate) fn wipe_and_unlink_at(dir_fd: &File, name: &str) -> io::Result<()> {
    if let Some((file, len)) = open_file_write_at(dir_fd, name)? {
        zero_wipe_fd(file, len)?;
    }
    unlink_at(dir_fd, name, false)
}

/// Erases `root_fd/<name>` by wiping its `state` and `state.tmp` and removing the then-empty
/// directory. An owned directory without all owner bits goes with `rmdir` alone, which fails
/// unless the directory is empty. A file in place of the directory gets the same wipe checks as
/// its children would. Any other content makes the final `unlinkat` fail, so erase never descends
/// below the state directory.
pub(crate) fn erase_state_dir_at(root_fd: &File, name: &str) -> io::Result<()> {
    if dir_lacks_owner_bits_at(root_fd, name)? {
        return unlink_at(root_fd, name, true);
    }
    let state_fd = match open_dir_at(root_fd, name) {
        Ok(fd) => fd,
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(()),
        Err(err) if matches!(err.raw_os_error(), Some(libc::ENOTDIR | libc::ELOOP)) => {
            return wipe_and_unlink_at(root_fd, name);
        }
        Err(err) => return Err(err),
    };
    wipe_and_unlink_at(&state_fd, STATE_FILE)?;
    wipe_and_unlink_at(&state_fd, STATE_TEMP_FILE)?;
    sync(&state_fd)?;
    drop(state_fd);
    unlink_at(root_fd, name, true)
}

/// Bound both the scan and the names held for sorting, even for unrelated entries.
const MAX_WALLET_ENTRIES: usize = 4096;

pub(crate) fn list_state_names(root: &Path, matches: fn(&str) -> bool) -> io::Result<Vec<String>> {
    let mut names = Vec::new();
    for (index, entry) in std::fs::read_dir(root)?.enumerate() {
        if index == MAX_WALLET_ENTRIES {
            return Err(ErrorKind::InvalidData.into());
        }
        if let Some(name) = entry?.file_name().to_str().filter(|name| matches(name)) {
            names.push(name.to_owned());
        }
    }
    names.sort();
    Ok(names)
}

/// Erases only allowlisted wallet files (`state-*/{state,state.tmp}`, `keyring.tmp`, `keyring` and
/// `erase.tmp`) via `*at` descriptors anchored to the locked `root_fd`. The erase record stays.
pub(crate) fn erase_wallet_dir_entries(root_path: &Path, root_fd: &File) -> io::Result<()> {
    fault::point("readdir.erase")?;
    for name in &list_state_names(root_path, is_hex_state_dir)? {
        erase_state_dir_at(root_fd, name)?;
    }
    wipe_and_unlink_at(root_fd, KEYRING_TEMP_FILE)?;
    wipe_keyring_and_unlink_at(root_fd, KEYRING_FILE)?;
    wipe_and_unlink_at(root_fd, ERASE_TEMP_FILE)?;
    sync(root_fd)
}
