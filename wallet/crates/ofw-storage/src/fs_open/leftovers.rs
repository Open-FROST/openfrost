//! The check that a found folder holds nothing but the leftovers of an interrupted create.

#![forbid(unsafe_code)]

use std::fs::{self, Metadata};
use std::io::{self, ErrorKind};
use std::os::unix::fs::MetadataExt;
use std::path::Path;

use crate::erase_record::read_erase_record;
use crate::fs_unix::current_uid;
use crate::layout::{
    is_hex_state_dir, KEYRING_FILE, KEYRING_TEMP_FILE, STATE_FILE, STATE_TEMP_FILE,
};
use crate::StorageError;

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

/// The owner's read and search bits, which a listing of a folder needs.
pub(crate) const OWNER_LIST: u32 = 0o500;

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
/// that `ofw_keyslot::start`'s sweep can clean. The sweep unlinks `keyring.tmp`. It gives an owned
/// state directory the mode `0700`, wipes the directory's files and unlinks the files. A state
/// directory that the owner may not list passes. The sweep's final `rmdir` then refuses any
/// unknown entry inside.
fn is_creation_leftover(entry: &fs::DirEntry) -> io::Result<bool> {
    let meta = entry.metadata()?;
    Ok(match entry.file_name().to_str() {
        Some(KEYRING_TEMP_FILE) => !meta.is_dir(),
        Some(name) if is_hex_state_dir(name) && meta.is_dir() => {
            let listable = meta.mode() & OWNER_LIST == OWNER_LIST;
            owned(&meta) && (!listable || holds_only(&entry.path(), is_state_file)?)
        }
        _ => false,
    })
}

/// Reports whether an entry of a state directory is a `state` or `state.tmp` that the sweep can
/// clean. The sweep unlinks a symlink or a hard link without a wipe. It wipes a single-link file
/// that this user owns, after it adds the owner's write bit when the bit is missing. A hard link
/// must be this user's too, because its other link can be the directory's other entry.
fn is_state_file(entry: &fs::DirEntry) -> io::Result<bool> {
    let name = entry.file_name();
    if name != STATE_FILE && name != STATE_TEMP_FILE {
        return Ok(false);
    }
    let meta = entry.metadata()?;
    let kind = meta.file_type();
    Ok(kind.is_symlink() || (kind.is_file() && owned(&meta)))
}

/// Reports whether this user owns an entry.
fn owned(meta: &Metadata) -> bool {
    meta.uid() == current_uid()
}
