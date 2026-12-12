//! Hardened [`ofw_keyslot::Root`] directory handle with exclusive `flock` and Time Machine xattr.

#![forbid(unsafe_code)]

use std::fs::{self, File, TryLockError};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ofw_keyslot::{IoError, Root, MAX_KEYRING_LEN, STATE_DIR_PREFIX};

use crate::fs_atomic::{
    clear_dir_entries, read_capped, remove_entry_no_follow, write_temp_and_sync,
};
use crate::fs_unix::{
    check_regular_single_link, create_dir_0700, exclude_from_time_machine_fd, metadata_dev_ino,
    open_dir_hardened, open_file_read_hardened,
};
use crate::{BackupWarning, StorageError};

const KEYRING_FILE: &str = "keyring";
const KEYRING_TEMP_FILE: &str = "keyring.tmp";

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
    /// Opens an existing owned wallet directory, takes its exclusive `flock` and applies xattr.
    pub fn open_existing(path: PathBuf) -> Result<Self, StorageError> {
        let (dir, dev_ino) = open_dir_hardened(&path).map_err(|err| {
            if err.kind() == ErrorKind::NotFound {
                StorageError::NotFound
            } else {
                StorageError::Io("open_dir", err.kind())
            }
        })?;
        match dir.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => return Err(StorageError::InUse),
            Err(TryLockError::Error(err)) => return Err(StorageError::Io("lock", err.kind())),
        }
        let backup_warning = exclude_from_time_machine_fd(&dir)
            .err()
            .map(|err| BackupWarning::TimeMachineExclusionFailed(err.kind()));
        Ok(Self {
            path,
            dir_fd: Arc::new(dir),
            dev_ino,
            session: 0,
            backup_warning,
        })
    }

    /// Creates `path` with mode `0o700` when absent, then opens and exclusively locks the root.
    pub fn create_or_open(path: PathBuf) -> Result<Self, StorageError> {
        if let Err(err) = fs::symlink_metadata(&path) {
            if err.kind() == ErrorKind::NotFound {
                match create_dir_0700(&path) {
                    Ok(()) => {}
                    Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
                    Err(e) => return Err(StorageError::Io("create_dir", e.kind())),
                }
            } else {
                return Err(StorageError::Io("stat_dir", err.kind()));
            }
        }
        Self::open_existing(path)
    }

    /// Returns the root directory path.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Returns any non-fatal backup exclusion warning observed while opening the directory.
    pub fn backup_warning(&self) -> Option<BackupWarning> {
        self.backup_warning
    }

    /// Verifies that `self.path` still resolves to the locked directory's `(dev, ino)`.
    fn verify_root_identity(&self, op: &'static str) -> Result<(), IoError> {
        let meta = fs::symlink_metadata(&self.path).map_err(|e| map_io(op, e))?;
        if !meta.file_type().is_dir() || metadata_dev_ino(&meta) != self.dev_ino {
            return Err(IoError::new(op, ErrorKind::InvalidInput));
        }
        Ok(())
    }

    /// Returns a cloned `Arc` to the open root directory descriptor for parent-dir `sync_all`.
    pub(crate) fn dir_fd(&self) -> Arc<File> {
        Arc::clone(&self.dir_fd)
    }

    /// Returns the verified `(dev, ino)` identity of the locked root directory.
    #[cfg(test)]
    pub(crate) fn dev_ino(&self) -> (u64, u64) {
        self.dev_ino
    }

    /// Zero-wipes and erases every child entry and the locked root directory after `(dev, ino)` check.
    pub(crate) fn erase_locked_dir(self) -> Result<(), StorageError> {
        self.verify_root_identity("erase_wallet")
            .map_err(|e| StorageError::Io("erase_wallet", e.kind()))?;
        clear_dir_entries(&self.path, 0).map_err(|e| StorageError::Io("erase_wallet", e.kind()))?;
        self.dir_fd
            .sync_all()
            .map_err(|e| StorageError::Io("erase_wallet", e.kind()))?;
        self.verify_root_identity("erase_wallet")
            .map_err(|e| StorageError::Io("erase_wallet", e.kind()))?;
        fs::remove_dir(&self.path).map_err(|e| StorageError::Io("erase_wallet", e.kind()))
    }
}

impl Drop for HardenedRoot {
    fn drop(&mut self) {
        // Explicit unlock ensures no inherited FD keeps the directory locked across a fork/exec.
        let _ = self.dir_fd.unlock();
    }
}

fn map_io(op: &'static str, err: io::Error) -> IoError {
    IoError::new(op, err.kind())
}

fn is_safe_state_name(name: &str) -> bool {
    name.starts_with(STATE_DIR_PREFIX)
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains('\0')
}

impl Root for HardenedRoot {
    fn read_keyring(&mut self) -> Result<Option<Vec<u8>>, IoError> {
        let path = self.path.join(KEYRING_FILE);
        read_capped(&path, MAX_KEYRING_LEN + 1).map_err(|kind| IoError::new("read_keyring", kind))
    }

    fn write_temp(&mut self, bytes: &[u8]) -> Result<(), IoError> {
        let temp = self.path.join(KEYRING_TEMP_FILE);
        remove_entry_no_follow(&temp).map_err(|e| map_io("write_temp", e))?;
        write_temp_and_sync(&temp, bytes).map_err(|e| {
            let _ = fs::remove_file(&temp);
            map_io("write_temp", e)
        })?;
        self.dir_fd.sync_all().map_err(|e| map_io("write_temp", e))
    }

    fn replace_keyring(&mut self) -> Result<(), IoError> {
        self.verify_root_identity("replace_keyring")?;
        let target = self.path.join(KEYRING_FILE);
        let temp = self.path.join(KEYRING_TEMP_FILE);
        check_regular_single_link(&target).map_err(|e| map_io("replace_keyring", e))?;
        if check_regular_single_link(&temp)
            .map_err(|e| map_io("replace_keyring", e))?
            .is_none()
        {
            return Err(IoError::new("replace_keyring", ErrorKind::NotFound));
        }
        fs::rename(&temp, &target).map_err(|e| map_io("replace_keyring", e))
    }

    fn sync_root(&mut self) -> Result<(), IoError> {
        self.dir_fd.sync_all().map_err(|e| map_io("sync_root", e))
    }

    fn sync_keyring(&mut self) -> Result<(), IoError> {
        let path = self.path.join(KEYRING_FILE);
        let file = open_file_read_hardened(&path).map_err(|e| map_io("sync_keyring", e))?;
        file.sync_all().map_err(|e| map_io("sync_keyring", e))
    }

    fn delete_temp(&mut self) -> Result<(), IoError> {
        remove_entry_no_follow(&self.path.join(KEYRING_TEMP_FILE))
            .map_err(|e| map_io("delete_temp", e))
    }

    fn states(&mut self) -> Result<Vec<String>, IoError> {
        let mut names = Vec::new();
        for entry in fs::read_dir(&self.path).map_err(|e| map_io("states", e))? {
            let entry = entry.map_err(|e| map_io("states", e))?;
            if let Some(name) = entry.file_name().to_str() {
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
        if !is_safe_state_name(name) {
            return Err(IoError::new("erase_state", ErrorKind::InvalidInput));
        }
        remove_entry_no_follow(&self.path.join(name)).map_err(|e| map_io("erase_state", e))
    }

    fn set_session(&mut self, session: u64) {
        self.session = session;
    }

    fn session(&self) -> u64 {
        self.session
    }
}
