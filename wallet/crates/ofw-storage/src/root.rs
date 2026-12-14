//! Hardened [`ofw_keyslot::Root`] directory handle with exclusive `flock` and Time Machine xattr.

#![forbid(unsafe_code)]

use std::fs::{self, File};
use std::io::{self, ErrorKind};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ofw_keyslot::IoError;

use crate::dir_origin::DirOrigin;
use crate::fs_atomic::erase_wallet_dir_entries;
use crate::fs_open::{
    anchor_canonical_path, ensure_dir_empty, ensure_owned_dir, lock_dir_exclusive, make_root_dir,
    metadata_dev_ino, mode_changed, open_dir_for_create, remove_made_dir, sync_parent_dir,
    tighten_dir_mode, validate_no_follow_path, OWNER_LIST, OWNER_SEARCH,
};
use crate::fs_unix::{exclude_from_time_machine_fd, fchmod_mode};
use crate::{BackupWarning, StorageError};

mod keyslot;

/// Hardened store root holding an exclusively locked directory descriptor for the session.
pub struct HardenedRoot {
    path: PathBuf,
    dir_fd: Arc<File>,
    dev_ino: (u64, u64),
    session: u64,
    backup_warning: Option<BackupWarning>,
}

impl std::fmt::Debug for HardenedRoot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HardenedRoot")
            .field("session", &self.session)
            .field("backup_warning", &self.backup_warning)
            .finish()
    }
}

impl HardenedRoot {
    fn from_locked(path: PathBuf, dir: File, dev_ino: (u64, u64)) -> Self {
        Self {
            path,
            dir_fd: Arc::new(dir),
            dev_ino,
            session: 0,
            backup_warning: None,
        }
    }

    /// Opens an existing owned `0700` directory and takes its exclusive `flock` without side
    /// effects. Any other mode fails with [`StorageError::PermissionsChanged`] before the open and
    /// again after the lock. A folder that the owner can't read thus gets the same answer.
    pub fn open_existing(path: PathBuf) -> Result<Self, StorageError> {
        refuse_changed_mode(&path)?;
        let root = Self::open_any_mode(path)?;
        let meta = (root.dir_fd.metadata()).map_err(|e| StorageError::Io("open_dir", e.kind()))?;
        if mode_changed(&meta) {
            return Err(StorageError::PermissionsChanged);
        }
        Ok(root)
    }

    /// Opens an existing owned directory whatever its mode, and takes its exclusive `flock`. Only
    /// [`Self::open_existing`] and the repair after the user's consent call this function.
    pub(crate) fn open_any_mode(path: PathBuf) -> Result<Self, StorageError> {
        let (dir, dev_ino) = open_dir_for_create(&path).map_err(|err| match err.kind() {
            ErrorKind::NotFound => StorageError::NotFound,
            kind => StorageError::Io("open_dir", kind),
        })?;
        lock_dir_exclusive(&dir)?;
        let canon = anchor_canonical_path(&path, dev_ino)?;
        Ok(Self::from_locked(canon, dir, dev_ino))
    }

    /// Sets the locked directory's mode to `0700` and checks the result.
    pub(crate) fn set_private_mode(&self) -> Result<(), StorageError> {
        tighten_dir_mode(&self.dir_fd)
    }

    /// Adds the owner's search bit through the locked descriptor when the bit is missing, and
    /// returns the mode from before the change. Every lookup inside the folder needs the bit.
    pub(crate) fn grant_owner_search(&self) -> Result<Option<libc::mode_t>, StorageError> {
        self.grant_owner(OWNER_SEARCH)
    }

    /// Adds the owner bits of `bits` that the folder lacks, through the locked descriptor. It
    /// returns the mode from before a change.
    fn grant_owner(&self, bits: u32) -> Result<Option<libc::mode_t>, StorageError> {
        let io = |e: io::Error| StorageError::Io("chmod_dir", e.kind());
        let mode = self.dir_fd.metadata().map_err(io)?.mode() & 0o7777;
        if mode & bits == bits {
            return Ok(None);
        }
        let invalid = StorageError::Io("chmod_dir", ErrorKind::InvalidData);
        let prior = libc::mode_t::try_from(mode).map_err(|_| invalid)?;
        let granted = libc::mode_t::try_from(mode | bits).map_err(|_| invalid)?;
        fchmod_mode(&self.dir_fd, granted).map_err(io)?;
        Ok(Some(prior))
    }

    /// Puts back a mode that [`Self::grant_owner`] changed.
    pub(crate) fn put_mode_back(&self, prior: libc::mode_t) -> Result<(), StorageError> {
        fchmod_mode(&self.dir_fd, prior).map_err(|e| StorageError::Io("chmod_dir", e.kind()))
    }

    /// Creates a new `0700` directory or locks an existing empty owned directory, tightening `0700`.
    /// It also returns the directory's prior state, for the restore after a definite failure.
    pub(crate) fn create_empty(path: PathBuf) -> Result<(Self, DirOrigin), StorageError> {
        validate_no_follow_path(&path).map_err(|e| StorageError::Io("create_dir", e.kind()))?;
        let made = match fs::symlink_metadata(&path) {
            Err(e) if e.kind() == ErrorKind::NotFound => {
                Some(make_root_dir(&path).map_err(|e| StorageError::Io("create_dir", e.kind()))?)
            }
            Err(e) => return Err(StorageError::Io("stat_dir", e.kind())),
            Ok(_) => None,
        };
        match (Self::lock_empty(&path, made), made) {
            (Err(StorageError::Io("open_dir", ErrorKind::PermissionDenied)), Some(made)) => {
                Err(refuse_umask(&path, made))
            }
            (locked, _) => locked,
        }
    }

    /// Locks the directory before any change. A failure before the lock leaves the directory to
    /// the session that may hold the lock. A later failure undoes this call's changes under the
    /// lock. `made` names the directory that this call made, and only that directory goes.
    pub(crate) fn lock_empty(
        path: &Path,
        made: Option<(u64, u64)>,
    ) -> Result<(Self, DirOrigin), StorageError> {
        let (dir, dev_ino) =
            open_dir_for_create(path).map_err(|e| StorageError::Io("open_dir", e.kind()))?;
        lock_dir_exclusive(&dir)?;
        let created = made == Some(dev_ino);
        let mut root = Self::from_locked(path.to_path_buf(), dir, dev_ino);
        let origin = match DirOrigin::capture(&root.dir_fd, created) {
            Ok(origin) => origin,
            Err(err) => {
                if created {
                    let _ = root.remove_locked_dir();
                }
                return Err(StorageError::Io("stat_dir", err.kind()));
            }
        };
        if let Err(err) = root.prepare_empty(created) {
            let _ = origin.restore(root);
            return Err(err);
        }
        Ok((root, origin))
    }

    /// Syncs a new directory's entry, anchors the canonical path, checks that the directory holds
    /// nothing of another wallet, and tightens its mode to `0700`. The check lists the folder. A
    /// folder that the owner may not list gets the owner's read and search bits first, and a
    /// failed check puts the old mode back.
    fn prepare_empty(&mut self, created: bool) -> Result<(), StorageError> {
        if created {
            sync_parent_dir(&self.path).map_err(|e| StorageError::Io("sync_parent", e.kind()))?;
        }
        self.path = anchor_canonical_path(&self.path, self.dev_ino)?;
        let granted = self.grant_owner(OWNER_LIST)?;
        if let Err(err) = ensure_dir_empty(&self.path) {
            if let Some(prior) = granted {
                let _ = self.put_mode_back(prior);
            }
            return Err(err);
        }
        tighten_dir_mode(&self.dir_fd)
    }

    /// Creates or opens an empty `0700` wallet directory, takes `flock` and applies backup xattr.
    pub fn create_or_open(path: PathBuf) -> Result<Self, StorageError> {
        let (mut root, _) = Self::create_empty(path)?;
        root.apply_time_machine_exclusion();
        Ok(root)
    }

    /// Applies macOS's Time Machine exclusion xattr on the locked directory descriptor. Returns
    /// whether this call added the attribute.
    pub(crate) fn apply_time_machine_exclusion(&mut self) -> bool {
        let applied = exclude_from_time_machine_fd(&self.dir_fd);
        self.backup_warning = (applied.as_ref().err())
            .map(|err| BackupWarning::TimeMachineExclusionFailed(err.kind()));
        applied.unwrap_or(false)
    }

    /// Returns the anchored canonical root directory path.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Returns any non-fatal backup exclusion warning observed while opening or creating the root.
    pub fn backup_warning(&self) -> Option<BackupWarning> {
        self.backup_warning
    }

    /// Verifies that `self.path` and `self.dir_fd` both match the locked root's `(dev, ino)`.
    pub(crate) fn verify_root_identity(&self, op: &'static str) -> Result<(), IoError> {
        let pmeta = fs::symlink_metadata(&self.path).map_err(|e| map_io(op, e))?;
        let fmeta = self.dir_fd.metadata().map_err(|e| map_io(op, e))?;
        if !pmeta.file_type().is_dir()
            || metadata_dev_ino(&pmeta) != self.dev_ino
            || metadata_dev_ino(&fmeta) != self.dev_ino
        {
            return Err(IoError::new(op, ErrorKind::InvalidInput));
        }
        Ok(())
    }

    /// Returns a cloned `Arc` to the open root directory descriptor for parent-dir `sync_all`.
    pub(crate) fn dir_fd(&self) -> Arc<File> {
        Arc::clone(&self.dir_fd)
    }

    /// Returns the verified `(dev, ino)` identity of the locked root directory.
    pub(crate) fn dev_ino(&self) -> (u64, u64) {
        self.dev_ino
    }

    /// Erases only allowlisted wallet entries (`keyring`, `keyring.tmp`, `state-*/{state,state.tmp}`).
    pub(crate) fn erase_wallet_entries_only(&mut self) -> Result<(), StorageError> {
        self.verify_root_identity("erase_wallet")
            .map_err(|e| StorageError::Io("erase_wallet", e.kind()))?;
        erase_wallet_dir_entries(&self.path, &self.dir_fd)
            .map_err(|e| StorageError::Io("erase_wallet", e.kind()))
    }

    /// Removes the now-empty root directory and syncs its parent directory.
    pub(crate) fn remove_locked_dir(self) -> Result<(), StorageError> {
        self.verify_root_identity("erase_wallet")
            .map_err(|e| StorageError::Io("erase_wallet", e.kind()))?;
        crate::fault::point("rmdir")
            .and_then(|()| fs::remove_dir(&self.path))
            .map_err(|e| StorageError::Io("erase_wallet", e.kind()))?;
        sync_parent_dir(&self.path).map_err(|e| StorageError::Io("sync_parent", e.kind()))
    }
}

impl Drop for HardenedRoot {
    fn drop(&mut self) {
        let _ = self.dir_fd.unlock();
    }
}

/// Refuses a folder whose mode changed, from the folder's own metadata before any open. A folder
/// without the owner's read or search bit can't open. This check gives such a folder the answer
/// of any other changed mode.
fn refuse_changed_mode(path: &Path) -> Result<(), StorageError> {
    let io = |e: io::Error| StorageError::Io("open_dir", e.kind());
    validate_no_follow_path(path).map_err(io)?;
    let meta = match fs::symlink_metadata(path) {
        Err(err) if err.kind() == ErrorKind::NotFound => return Err(StorageError::NotFound),
        meta => meta.map_err(io)?,
    };
    ensure_owned_dir(&meta, false).map_err(io)?;
    match mode_changed(&meta) {
        true => Err(StorageError::PermissionsChanged),
        false => Ok(()),
    }
}

/// Answers a folder that create made and then couldn't open. The umask cleared the owner's read
/// bit, or on macOS the search bit too. No session can hold the lock of a folder that no process
/// opens, so create removes the empty folder.
fn refuse_umask(path: &Path, made: (u64, u64)) -> StorageError {
    let _ = remove_made_dir(path, made);
    StorageError::RestrictiveUmask
}

fn map_io(op: &'static str, err: io::Error) -> IoError {
    IoError::new(op, err.kind())
}
