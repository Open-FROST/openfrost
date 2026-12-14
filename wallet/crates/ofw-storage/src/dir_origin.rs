//! What wallet creation changed on its directory, so that a definite failure can undo the change.

#![forbid(unsafe_code)]

use std::fs::File;
use std::io;
use std::os::unix::fs::MetadataExt;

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
}

impl DirOrigin {
    /// Records a directory's mode and backup exclusion before creation changes either.
    pub(crate) fn capture(dir: &File, created: bool) -> io::Result<Self> {
        let mode = libc::mode_t::try_from(dir.metadata()?.mode() & MODE_BITS)
            .map_err(|_| io::Error::from(io::ErrorKind::InvalidData))?;
        let excluded = has_time_machine_exclusion_fd(dir);
        Ok(Self {
            created,
            mode,
            excluded,
        })
    }

    /// Removes a directory that creation made, or gives an existing directory back its mode and
    /// backup exclusion. Removal fails while leftovers remain, and the next create sweeps the
    /// leftovers.
    pub(crate) fn restore(self, root: HardenedRoot) -> Result<(), StorageError> {
        if self.created {
            return root.remove_locked_dir();
        }
        let io_err = |e: io::Error| StorageError::Io("restore_dir", e.kind());
        root.verify_root_identity("restore_dir")
            .map_err(|e| StorageError::Io("restore_dir", e.kind()))?;
        let fd = root.dir_fd();
        if !self.excluded {
            remove_time_machine_exclusion_fd(&fd).map_err(io_err)?;
        }
        fchmod_mode(&fd, self.mode).map_err(io_err)
    }
}
