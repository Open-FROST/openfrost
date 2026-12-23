//! Hardened [`ofw_keyslot::Root`] directory handle with exclusive `flock` and Time Machine xattr.

#![forbid(unsafe_code)]

use std::fs::{self, File};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ofw_keyslot::IoError;

use crate::fs_atomic::{erase_wallet_dir_entries, sync};
use crate::fs_open::{
    anchor_canonical_path, ensure_dir_empty, ensure_owned_dir, is_umask_error, lacks_owner_bits,
    lock_dir_exclusive, make_dir, metadata_dev_ino, mode_changed, open_dir_for_create,
    sync_parent_dir, tighten_dir_mode, validate_no_follow_path,
};
use crate::fs_unix::exclude_from_time_machine_fd;
use crate::{BackupWarning, StorageError};

mod keyslot;

/// Hardened store root holding an exclusively locked directory descriptor for the session.
pub struct HardenedRoot {
    path: PathBuf,
    dir_fd: Arc<File>,
    dev_ino: (u64, u64),
    session: u64,
    /// A partial restore can have a valid slot but lack its matching state.
    pub(crate) preserve_generations: bool,
    backup_warning: Option<BackupWarning>,
    /// Notes that a umask cleared an owner bit of a new `keyring.tmp`.
    umask_refused: bool,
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
            preserve_generations: false,
            backup_warning: None,
            umask_refused: false,
        }
    }

    /// Opens an existing owned `0700` directory and takes its exclusive `flock` without side
    /// effects. Any other mode fails with [`StorageError::PermissionsChanged`].
    pub fn open_existing(path: PathBuf) -> Result<Self, StorageError> {
        Self::open_unless(path, mode_changed)
    }

    /// Opens an existing owned directory that keeps every owner bit, for the repair after the
    /// user's consent. A folder without an owner bit fails with
    /// [`StorageError::PermissionsChanged`].
    pub(crate) fn open_for_repair(path: PathBuf) -> Result<Self, StorageError> {
        Self::open_unless(path, lacks_owner_bits)
    }

    /// Opens an existing owned directory and takes its exclusive `flock`. A mode that `refused`
    /// names fails with [`StorageError::PermissionsChanged`] before the open and again after the
    /// lock. A folder that the owner can't read thus gets the same answer.
    fn open_unless(
        path: PathBuf,
        refused: fn(&fs::Metadata) -> bool,
    ) -> Result<Self, StorageError> {
        refuse_mode(&path, refused)?;
        let (dir, dev_ino) = open_dir_for_create(&path).map_err(|err| match err.kind() {
            ErrorKind::NotFound => StorageError::NotFound,
            kind => StorageError::Io("open_dir", kind),
        })?;
        lock_dir_exclusive(&dir)?;
        let meta = dir
            .metadata()
            .map_err(|e| StorageError::Io("open_dir", e.kind()))?;
        if refused(&meta) {
            return Err(StorageError::PermissionsChanged);
        }
        let canon = anchor_canonical_path(&path, dev_ino)?;
        Ok(Self::from_locked(canon, dir, dev_ino))
    }

    /// Clears the locked directory's group, other and special bits, checks the result and syncs
    /// the directory so the `0700` mode survives a power loss.
    pub(crate) fn set_private_mode(&self) -> Result<(), StorageError> {
        tighten_dir_mode(&self.dir_fd)?;
        sync(&self.dir_fd).map_err(|e| StorageError::Io("chmod_dir", e.kind()))
    }

    /// Creates a new `0700` directory, or locks a found empty owned directory and tightens the
    /// directory to `0700`. It also returns whether this call made the directory. A found folder
    /// without an owner bit fails with [`StorageError::PermissionsChanged`] before the open. A
    /// failure after the lock removes a made directory and leaves a found directory's mode.
    pub(crate) fn create_empty(path: PathBuf) -> Result<(Self, bool), StorageError> {
        validate_no_follow_path(&path).map_err(|e| StorageError::Io("create_dir", e.kind()))?;
        let made = match fs::symlink_metadata(&path) {
            Err(e) if e.kind() == ErrorKind::NotFound => {
                Some(make_dir(&path).map_err(|e| match is_umask_error(&e) {
                    true => StorageError::RestrictiveUmask,
                    false => StorageError::Io("create_dir", e.kind()),
                })?)
            }
            Err(e) => return Err(StorageError::Io("stat_dir", e.kind())),
            Ok(meta) => refuse_found(&meta).map(|()| None)?,
        };
        Self::lock_empty(&path, made)
    }

    /// Locks the directory before any change. A failure before the lock leaves the directory to
    /// the session that may hold the lock. `made` names the directory that this call made, and
    /// only that directory goes after a later failure.
    pub(crate) fn lock_empty(
        path: &Path,
        made: Option<(u64, u64)>,
    ) -> Result<(Self, bool), StorageError> {
        let (dir, dev_ino) =
            open_dir_for_create(path).map_err(|e| StorageError::Io("open_dir", e.kind()))?;
        lock_dir_exclusive(&dir)?;
        let created = made == Some(dev_ino);
        let mut root = Self::from_locked(path.to_path_buf(), dir, dev_ino);
        match root.prepare_empty() {
            Ok(()) => Ok((root, created)),
            Err(err) => {
                if created {
                    let _ = root.remove_locked_dir();
                }
                Err(err)
            }
        }
    }

    /// Syncs the directory's entry, anchors the canonical path, checks that the directory is
    /// empty, and then tightens its mode to `0700`. A found directory can come from a create that
    /// stopped before its sync, so every call syncs. The check changes no mode, so a refused
    /// folder keeps its mode.
    fn prepare_empty(&mut self) -> Result<(), StorageError> {
        sync_parent_dir(&self.path).map_err(|e| StorageError::Io("sync_parent", e.kind()))?;
        self.path = anchor_canonical_path(&self.path, self.dev_ino)?;
        let meta = self.dir_fd.metadata();
        refuse_found(&meta.map_err(|e| StorageError::Io("open_dir", e.kind()))?)?;
        ensure_dir_empty(&self.path)?;
        tighten_dir_mode(&self.dir_fd)
    }

    /// Creates or opens an empty `0700` wallet directory, takes `flock` and applies backup xattr.
    pub fn create_or_open(path: PathBuf) -> Result<Self, StorageError> {
        let (mut root, _) = Self::create_empty(path)?;
        root.apply_time_machine_exclusion();
        Ok(root)
    }

    /// Applies macOS's Time Machine exclusion xattr on the locked directory descriptor. A failure
    /// only sets [`Self::backup_warning`].
    pub(crate) fn apply_time_machine_exclusion(&mut self) {
        let applied = exclude_from_time_machine_fd(&self.dir_fd);
        self.backup_warning =
            (applied.err()).map(|err| BackupWarning::TimeMachineExclusionFailed(err.kind()));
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

    /// Reports whether a umask cleared an owner bit of a new `keyring.tmp` since the last call.
    pub(crate) fn take_umask_refused(&mut self) -> bool {
        std::mem::take(&mut self.umask_refused)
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

/// Refuses a folder whose mode `refused` names, from the folder's own metadata before any open. A
/// folder without the owner's read bit can't open. This check gives such a folder the answer of
/// any other refused mode.
fn refuse_mode(path: &Path, refused: fn(&fs::Metadata) -> bool) -> Result<(), StorageError> {
    let io = |e: io::Error| StorageError::Io("open_dir", e.kind());
    validate_no_follow_path(path).map_err(io)?;
    let meta = match fs::symlink_metadata(path) {
        Err(err) if err.kind() == ErrorKind::NotFound => return Err(StorageError::NotFound),
        meta => meta.map_err(io)?,
    };
    ensure_owned_dir(&meta, false).map_err(io)?;
    match refused(&meta) {
        true => Err(StorageError::PermissionsChanged),
        false => Ok(()),
    }
}

/// Refuses an owned folder without an owner bit. Create reads the folder's own mode, so a folder
/// that the owner can't list or search gets the answer of any other lost owner bit.
fn refuse_found(meta: &fs::Metadata) -> Result<(), StorageError> {
    let owned_dir = ensure_owned_dir(meta, false).is_ok();
    match owned_dir && lacks_owner_bits(meta) {
        true => Err(StorageError::PermissionsChanged),
        false => Ok(()),
    }
}

fn map_io(op: &'static str, err: io::Error) -> IoError {
    IoError::new(op, err.kind())
}
