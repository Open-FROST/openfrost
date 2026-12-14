//! Design 24's erase-pending record: the file `erase`, holding exactly the 8 bytes `OFERASE1`.

#![forbid(unsafe_code)]

use std::fs::File;
use std::io::ErrorKind;
use std::path::Path;
use std::sync::Arc;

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
/// Other content in `erase` is an error. So is an entry that isn't an owned single-link regular
/// file without group or other bits, such as a `0644` file or a folder. Neither counts as an
/// erase, and erase doesn't replace either, because a newer app may have written the entry. A
/// record in a `0600` or `0400` file counts.
pub(crate) fn read_erase_record(dir: &Path) -> Result<bool, StorageError> {
    match read_capped(&dir.join(ERASE_FILE), ERASE_RECORD.len() + 1) {
        Ok(None) => Ok(false),
        Ok(Some(bytes)) if bytes == ERASE_RECORD => Ok(true),
        Ok(Some(_)) => Err(StorageError::Io(OP, ErrorKind::InvalidData)),
        Err(kind) => Err(StorageError::Io(OP, kind)),
    }
}

/// Writes the record through `erase.tmp` and a rename, syncing the file and the directory. A
/// failure after the rename leaves the record.
pub(crate) fn write_erase_record(root: &HardenedRoot) -> Result<(), StorageError> {
    let io = |kind| StorageError::Io(OP, kind);
    root.verify_root_identity(OP).map_err(|e| io(e.kind()))?;
    let (dir, fd) = (root.path(), root.dir_fd());
    let record = (dir.join(ERASE_FILE), dir.join(ERASE_TEMP_FILE));
    write_atomic(&fd, &record.0, &record.1, ERASE_RECORD).map_err(|err| match err {
        AtomicWriteError::Umask => StorageError::RestrictiveUmask,
        AtomicWriteError::PreRename(kind) | AtomicWriteError::PostRename(kind) => io(kind),
    })
}

/// Syncs the directory of a found record. A crash can leave a record that only the page cache
/// holds, so a resumed erase makes the record durable before its first destructive step.
pub(crate) fn sync_found_record(root: &HardenedRoot) -> Result<(), StorageError> {
    let io = |kind| StorageError::Io(OP, kind);
    root.verify_root_identity(OP).map_err(|e| io(e.kind()))?;
    sync(&root.dir_fd()).map_err(|e| io(e.kind()))
}

/// Deletes erase's record, last of every wallet entry, and syncs the directory.
///
/// The erase is done once the unlink succeeds. A failed sync after the unlink only lets a power
/// loss bring the record back, and the next erase then resumes and finishes.
pub(crate) fn remove_erase_record(root: &HardenedRoot) -> Result<(), StorageError> {
    let fd = unlink_record(root)?;
    let _ = sync(&fd);
    Ok(())
}

/// Names how create's removal of its record failed.
#[derive(Debug)]
pub(crate) enum RemovalFailure {
    /// The unlink failed, so the record stays.
    Kept(StorageError),
    /// The unlink succeeded, and the directory's sync failed.
    NotDurable,
}

/// Deletes create's record and syncs the directory. A failed sync is an error here, because a
/// power loss could bring the record back over a wallet that the caller already filled.
pub(crate) fn remove_create_record(root: &HardenedRoot) -> Result<(), RemovalFailure> {
    let fd = unlink_record(root).map_err(RemovalFailure::Kept)?;
    sync(&fd).map_err(|_| RemovalFailure::NotDurable)
}

/// Unlinks the record and returns the directory's descriptor for the sync.
fn unlink_record(root: &HardenedRoot) -> Result<Arc<File>, StorageError> {
    let io = |kind| StorageError::Io(OP, kind);
    root.verify_root_identity(OP).map_err(|e| io(e.kind()))?;
    let fd = root.dir_fd();
    unlink_at(&fd, ERASE_FILE, false).map_err(|e| io(e.kind()))?;
    Ok(fd)
}
