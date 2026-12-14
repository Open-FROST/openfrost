//! What wallet creation changed on its directory, so that a definite failure can undo the change.

#![forbid(unsafe_code)]

use std::fs::{self, File};
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

use crate::fs_unix::{fchmod_mode, remove_time_machine_exclusion_fd};
use crate::root::HardenedRoot;
use crate::StorageError;

/// Permission and special mode bits that `fchmod` restores.
const MODE_BITS: u32 = 0o7777;

/// This record holds a wallet directory's mode from before creation, and whether creation added
/// the backup exclusion.
#[derive(Clone, Copy, Debug)]
pub(crate) struct DirOrigin {
    created: bool,
    mode: libc::mode_t,
    added_exclusion: bool,
}

impl DirOrigin {
    /// Records a directory's mode before creation changes the directory.
    pub(crate) fn capture(dir: &File, created: bool) -> io::Result<Self> {
        crate::fault::point("fstat")?;
        let mode = libc::mode_t::try_from(dir.metadata()?.mode() & MODE_BITS)
            .map_err(|_| io::Error::from(io::ErrorKind::InvalidData))?;
        Ok(Self {
            created,
            mode,
            added_exclusion: false,
        })
    }

    /// Notes whether create's backup exclusion added the attribute, so that restore removes only
    /// an exclusion that create added.
    pub(crate) fn note_exclusion(&mut self, added: bool) {
        self.added_exclusion = added;
    }

    /// Removes a directory that creation made, or undoes creation's changes to a found directory.
    /// Either step refuses a directory that still holds an entry. Leftovers keep the directory
    /// private and out of backups until the next create sweeps the leftovers. Restore puts the
    /// mode back even when the exclusion removal fails, and returns the first failure.
    pub(crate) fn restore(self, root: HardenedRoot) -> Result<(), StorageError> {
        if self.created {
            return root.remove_locked_dir();
        }
        let io_err = |e: io::Error| StorageError::Io("restore_dir", e.kind());
        root.verify_root_identity("restore_dir")
            .map_err(|e| StorageError::Io("restore_dir", e.kind()))?;
        ensure_nothing_left(root.path()).map_err(io_err)?;
        let fd = root.dir_fd();
        let unexcluded = match self.added_exclusion {
            true => remove_time_machine_exclusion_fd(&fd),
            false => Ok(()),
        };
        let restored = fchmod_mode(&fd, self.mode);
        unexcluded.and(restored).map_err(io_err)
    }
}

/// Refuses a directory that holds an entry, or whose listing fails. A refusal keeps the
/// directory private and excluded, the safe state, until the next create runs.
fn ensure_nothing_left(dir: &Path) -> io::Result<()> {
    crate::fault::point("readdir")?;
    match fs::read_dir(dir)?.next() {
        None => Ok(()),
        Some(_) => Err(io::Error::from(io::ErrorKind::DirectoryNotEmpty)),
    }
}
