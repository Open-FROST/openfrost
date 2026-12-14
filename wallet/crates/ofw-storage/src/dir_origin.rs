//! What wallet creation changed on its directory, so that a definite failure can undo the change.

#![forbid(unsafe_code)]

use std::fs::{self, File};
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

use crate::fs_unix::{
    fchmod_mode, has_time_machine_exclusion_fd, remove_time_machine_exclusion_fd,
};
use crate::root::HardenedRoot;
use crate::StorageError;

/// Permission and special mode bits that `fchmod` restores.
const MODE_BITS: u32 = 0o7777;

/// This record holds a wallet directory's mode and backup exclusion from before creation.
#[derive(Clone, Copy, Debug)]
pub(crate) struct DirOrigin {
    created: bool,
    mode: libc::mode_t,
    excluded: bool,
    added_exclusion: bool,
}

impl DirOrigin {
    /// Records a directory's mode and backup exclusion before creation changes the directory. An
    /// exclusion that can't be read counts as present, so that restore never removes the exclusion.
    pub(crate) fn capture(dir: &File, created: bool) -> io::Result<Self> {
        let mode = libc::mode_t::try_from(dir.metadata()?.mode() & MODE_BITS)
            .map_err(|_| io::Error::from(io::ErrorKind::InvalidData))?;
        let excluded = has_time_machine_exclusion_fd(dir).unwrap_or(true);
        Ok(Self {
            created,
            mode,
            excluded,
            added_exclusion: false,
        })
    }

    /// Notes whether create's backup exclusion took effect, so that restore removes the exclusion
    /// only when create added the exclusion.
    pub(crate) fn note_exclusion(&mut self, applied: bool) {
        self.added_exclusion = applied && !self.excluded;
    }

    /// Removes a directory that creation made, or undoes creation's changes to a found directory.
    /// Either step refuses a directory that still holds an entry. Leftovers keep the directory
    /// private and out of backups until the next create sweeps them. Restore puts the mode back
    /// even when the exclusion removal fails, and returns the first failure.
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

/// Refuses a directory that holds an entry, or whose listing fails.
fn ensure_nothing_left(dir: &Path) -> io::Result<()> {
    match fs::read_dir(dir)?.next() {
        None => Ok(()),
        Some(_) => Err(io::Error::from(io::ErrorKind::DirectoryNotEmpty)),
    }
}
