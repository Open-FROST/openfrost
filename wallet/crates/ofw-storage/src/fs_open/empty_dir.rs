//! The check that a found folder is empty, before create writes its erase record.

#![forbid(unsafe_code)]

use std::fs;
use std::io::{self, ErrorKind};
use std::path::Path;

use crate::erase_record::read_erase_record;
use crate::layout::{ERASE_TEMP_FILE, KEYRING_FILE};
use crate::StorageError;

/// Refuses a directory that holds an erase record, a keyring or any other entry. Only a regular
/// `erase.tmp` passes. A crash in create's record write leaves the file, and the next record
/// write replaces the file.
pub(crate) fn ensure_dir_empty(canon: &Path) -> Result<(), StorageError> {
    if read_erase_record(canon)?.is_some() {
        return Err(StorageError::ErasePending);
    }
    if fs::symlink_metadata(canon.join(KEYRING_FILE)).is_ok() {
        return Err(StorageError::AlreadyExists);
    }
    let io = |e: io::Error| StorageError::Io("create_dir", e.kind());
    if !holds_only_a_record_temp(canon).map_err(io)? {
        return Err(StorageError::Io("create_dir", ErrorKind::DirectoryNotEmpty));
    }
    Ok(())
}

/// Reports whether `dir` holds nothing but a regular `erase.tmp`. The listing decides what a
/// rollback may later wipe, so the listing has its own fault point.
fn holds_only_a_record_temp(dir: &Path) -> io::Result<bool> {
    crate::fault::point("readdir")?;
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if entry.file_name() != ERASE_TEMP_FILE || !entry.file_type()?.is_file() {
            return Ok(false);
        }
    }
    Ok(true)
}
