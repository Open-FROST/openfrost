//! Design 24's erase-pending record: the file `erase`, holding exactly the 8 bytes `OFERASE1`.

#![forbid(unsafe_code)]

use std::io::ErrorKind;

use crate::fs_atomic::{read_capped, write_atomic, AtomicWriteError};
use crate::fs_unix::unlink_at;
use crate::layout::{ERASE_FILE, ERASE_RECORD, ERASE_TEMP_FILE};
use crate::root::HardenedRoot;
use crate::StorageError;

const OP: &str = "erase_record";

/// Reports whether `root` holds an erase-pending record.
///
/// Any other content in `erase`, or an `erase` entry that isn't an owned `0600` regular file, is
/// reported as an error and never read as an erase.
pub(crate) fn erase_pending(root: &HardenedRoot) -> Result<bool, StorageError> {
    root.verify_root_identity(OP)
        .map_err(|e| StorageError::Io(OP, e.kind()))?;
    match read_capped(&root.path().join(ERASE_FILE), ERASE_RECORD.len() + 1) {
        Ok(None) => Ok(false),
        Ok(Some(bytes)) if bytes == ERASE_RECORD => Ok(true),
        Ok(Some(_)) => Err(StorageError::Io(OP, ErrorKind::InvalidData)),
        Err(kind) => Err(StorageError::Io(OP, kind)),
    }
}

/// Writes the record through `erase.tmp` and a rename, syncing the file and the directory.
pub(crate) fn write_erase_record(root: &HardenedRoot) -> Result<(), StorageError> {
    root.verify_root_identity(OP)
        .map_err(|e| StorageError::Io(OP, e.kind()))?;
    let (dir, fd) = (root.path(), root.dir_fd());
    write_atomic(
        &fd,
        &dir.join(ERASE_FILE),
        &dir.join(ERASE_TEMP_FILE),
        ERASE_RECORD,
    )
    .map_err(|err| match err {
        AtomicWriteError::PreRename(kind) | AtomicWriteError::PostRename(kind) => {
            StorageError::Io(OP, kind)
        }
    })
}

/// Deletes the record, last of every wallet entry, and syncs the directory.
pub(crate) fn remove_erase_record(root: &HardenedRoot) -> Result<(), StorageError> {
    root.verify_root_identity(OP)
        .map_err(|e| StorageError::Io(OP, e.kind()))?;
    let fd = root.dir_fd();
    unlink_at(&fd, ERASE_FILE, false)
        .and_then(|()| fd.sync_all())
        .map_err(|e| StorageError::Io(OP, e.kind()))
}
