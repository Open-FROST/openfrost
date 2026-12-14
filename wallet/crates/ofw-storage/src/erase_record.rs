//! Design 24's erase-pending record: the file `erase`, holding exactly the 8 bytes `OFERASE1`.

#![forbid(unsafe_code)]

use std::io::ErrorKind;
use std::path::Path;

use crate::fs_atomic::{read_capped, sync, write_atomic, AtomicWriteError};
use crate::fs_unix::unlink_at;
use crate::layout::{ERASE_FILE, ERASE_RECORD, ERASE_TEMP_FILE};
use crate::root::HardenedRoot;
use crate::StorageError;

const OP: &str = "erase_record";

/// Reports whether `root` holds an erase-pending record.
pub(crate) fn erase_pending(root: &HardenedRoot) -> Result<bool, StorageError> {
    root.verify_root_identity(OP)
        .map_err(|e| StorageError::Io(OP, e.kind()))?;
    read_erase_record(root.path())
}

/// Reports whether the directory `dir` holds an erase-pending record. Create, open, probe and
/// erase all check the record through this function.
///
/// Other content in `erase` is an error, and so is an entry that isn't an owned `0600` regular
/// file. Neither counts as an erase, and erase doesn't replace either, because a newer app may
/// have written the entry.
pub(crate) fn read_erase_record(dir: &Path) -> Result<bool, StorageError> {
    match read_capped(&dir.join(ERASE_FILE), ERASE_RECORD.len() + 1) {
        Ok(None) => Ok(false),
        Ok(Some(bytes)) if bytes == ERASE_RECORD => Ok(true),
        Ok(Some(_)) => Err(StorageError::Io(OP, ErrorKind::InvalidData)),
        Err(kind) => Err(StorageError::Io(OP, kind)),
    }
}

/// Tells a record write that failed before the record's rename from one that failed after.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RecordWriteError {
    /// The rename never ran, so the directory holds no record.
    Unpublished(ErrorKind),
    /// The rename ran, and the directory sync after the rename failed. The record exists.
    Published(ErrorKind),
}

impl From<RecordWriteError> for StorageError {
    fn from(err: RecordWriteError) -> Self {
        match err {
            RecordWriteError::Unpublished(kind) | RecordWriteError::Published(kind) => {
                StorageError::Io(OP, kind)
            }
        }
    }
}

/// Writes the record through `erase.tmp` and a rename, syncing the file and the directory.
pub(crate) fn write_erase_record(root: &HardenedRoot) -> Result<(), RecordWriteError> {
    root.verify_root_identity(OP)
        .map_err(|e| RecordWriteError::Unpublished(e.kind()))?;
    let (dir, fd) = (root.path(), root.dir_fd());
    let record = (dir.join(ERASE_FILE), dir.join(ERASE_TEMP_FILE));
    write_atomic(&fd, &record.0, &record.1, ERASE_RECORD).map_err(|err| match err {
        AtomicWriteError::PreRename(kind) => RecordWriteError::Unpublished(kind),
        AtomicWriteError::PostRename(kind) => RecordWriteError::Published(kind),
    })
}

/// Deletes the record, last of every wallet entry, and syncs the directory.
///
/// The erase is done once the unlink succeeds. A failed sync after the unlink only lets a power
/// loss bring the record back, and the next erase then resumes and finishes.
pub(crate) fn remove_erase_record(root: &HardenedRoot) -> Result<(), StorageError> {
    root.verify_root_identity(OP)
        .map_err(|e| StorageError::Io(OP, e.kind()))?;
    let fd = root.dir_fd();
    unlink_at(&fd, ERASE_FILE, false).map_err(|e| StorageError::Io(OP, e.kind()))?;
    let _ = sync(&fd);
    Ok(())
}
