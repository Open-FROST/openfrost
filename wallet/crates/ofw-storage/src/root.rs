//! Hardened [`ofw_keyslot::Root`] directory handle with exclusive `flock` and Time Machine xattr.

#![forbid(unsafe_code)]

use std::fs::{self, File};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ofw_keyslot::{IoError, Root, MAX_KEYRING_LEN, STATE_DIR_PREFIX};

use crate::dir_origin::DirOrigin;
use crate::fs_atomic::{
    erase_state_dir_at, erase_wallet_dir_entries, read_capped, rename, sync, write_temp_and_sync,
};
use crate::fs_open::{
    anchor_canonical_path, check_regular_single_link, create_dir_0700, ensure_dir_empty,
    lock_dir_exclusive, metadata_dev_ino, mode_changed, open_dir_for_create,
    open_file_read_hardened, sync_parent_dir, tighten_dir_mode, validate_no_follow_path,
};
use crate::fs_unix::{exclude_from_time_machine_fd, unlink_at};
use crate::layout::{is_hex_state_dir, KEYRING_FILE, KEYRING_TEMP_FILE};
use crate::{BackupWarning, StorageError};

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
    /// effects. Any other mode fails with [`StorageError::PermissionsChanged`].
    pub fn open_existing(path: PathBuf) -> Result<Self, StorageError> {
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

    /// Creates a new `0700` directory or locks an existing empty owned directory, tightening `0700`.
    /// It also returns the directory's prior state, for the restore after a definite failure.
    pub(crate) fn create_empty(path: PathBuf) -> Result<(Self, DirOrigin), StorageError> {
        validate_no_follow_path(&path).map_err(|e| StorageError::Io("create_dir", e.kind()))?;
        let created = match fs::symlink_metadata(&path) {
            Err(e) if e.kind() == ErrorKind::NotFound => {
                create_dir_0700(&path).map_err(|e| StorageError::Io("create_dir", e.kind()))?;
                true
            }
            Err(e) => return Err(StorageError::Io("stat_dir", e.kind())),
            Ok(_) => false,
        };
        Self::lock_empty(&path, created)
    }

    /// Locks the directory before any change. A failure before the lock leaves the directory to
    /// the session that may hold the lock. A later failure undoes this call's changes under the
    /// lock, which removes a directory that this call made.
    fn lock_empty(path: &Path, created: bool) -> Result<(Self, DirOrigin), StorageError> {
        let (dir, dev_ino) =
            open_dir_for_create(path).map_err(|e| StorageError::Io("open_dir", e.kind()))?;
        lock_dir_exclusive(&dir)?;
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
    /// nothing of another wallet, and tightens its mode to `0700`.
    fn prepare_empty(&mut self, created: bool) -> Result<(), StorageError> {
        if created {
            sync_parent_dir(&self.path).map_err(|e| StorageError::Io("sync_parent", e.kind()))?;
        }
        self.path = anchor_canonical_path(&self.path, self.dev_ino)?;
        ensure_dir_empty(&self.path)?;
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

fn map_io(op: &'static str, err: io::Error) -> IoError {
    IoError::new(op, err.kind())
}

fn is_safe_state_name(name: &str) -> bool {
    name.starts_with(STATE_DIR_PREFIX) && !name.contains(['/', '\\', '\0'])
}

impl Root for HardenedRoot {
    fn read_keyring(&mut self) -> Result<Option<Vec<u8>>, IoError> {
        self.verify_root_identity("read_keyring")?;
        read_capped(&self.path.join(KEYRING_FILE), MAX_KEYRING_LEN + 1)
            .map_err(|kind| IoError::new("read_keyring", kind))
    }

    fn write_temp(&mut self, bytes: &[u8]) -> Result<(), IoError> {
        self.verify_root_identity("write_temp")?;
        let temp = self.path.join(KEYRING_TEMP_FILE);
        self.delete_temp()
            .map_err(|e| IoError::new("write_temp", e.kind()))?;
        write_temp_and_sync(&temp, bytes).map_err(|e| {
            let _ = unlink_at(&self.dir_fd, KEYRING_TEMP_FILE, false);
            map_io("write_temp", e)
        })?;
        sync(&self.dir_fd).map_err(|e| map_io("write_temp", e))
    }

    fn replace_keyring(&mut self) -> Result<(), IoError> {
        self.verify_root_identity("replace_keyring")?;
        let (target, temp) = (
            self.path.join(KEYRING_FILE),
            self.path.join(KEYRING_TEMP_FILE),
        );
        check_regular_single_link(&target).map_err(|e| map_io("replace_keyring", e))?;
        if check_regular_single_link(&temp)
            .map_err(|e| map_io("replace_keyring", e))?
            .is_none()
        {
            return Err(IoError::new("replace_keyring", ErrorKind::NotFound));
        }
        rename(&temp, &target).map_err(|e| map_io("replace_keyring", e))
    }

    fn sync_root(&mut self) -> Result<(), IoError> {
        self.verify_root_identity("sync_root")?;
        sync(&self.dir_fd).map_err(|e| map_io("sync_root", e))
    }

    fn sync_keyring(&mut self) -> Result<(), IoError> {
        self.verify_root_identity("sync_keyring")?;
        let file = open_file_read_hardened(&self.path.join(KEYRING_FILE))
            .map_err(|e| map_io("sync_keyring", e))?;
        sync(&file).map_err(|e| map_io("sync_keyring", e))
    }

    fn delete_temp(&mut self) -> Result<(), IoError> {
        self.verify_root_identity("delete_temp")?;
        unlink_at(&self.dir_fd, KEYRING_TEMP_FILE, false).map_err(|e| map_io("delete_temp", e))
    }

    fn states(&mut self) -> Result<Vec<String>, IoError> {
        self.verify_root_identity("states")?;
        let mut names = Vec::new();
        for entry in fs::read_dir(&self.path).map_err(|e| map_io("states", e))? {
            if let Some(name) = entry.map_err(|e| map_io("states", e))?.file_name().to_str() {
                if is_safe_state_name(name) {
                    names.push(name.to_owned());
                }
            }
        }
        names.sort();
        Ok(names)
    }

    fn erase_state(&mut self, name: &str) -> Result<(), IoError> {
        self.verify_root_identity("erase_state")?;
        if !is_hex_state_dir(name) {
            return Err(IoError::new("erase_state", ErrorKind::InvalidInput));
        }
        erase_state_dir_at(&self.dir_fd, name).map_err(|e| map_io("erase_state", e))
    }

    fn set_session(&mut self, session: u64) {
        self.session = session;
    }

    fn session(&self) -> u64 {
        self.session
    }
}
