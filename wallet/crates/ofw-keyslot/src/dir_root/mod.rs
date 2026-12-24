//! This module implements [`Root`] over a real filesystem directory with `std::fs`.

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_pending;

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use crate::format::MAX_KEYRING_LEN;
use crate::pending::MAX_PENDING_LEN;
use crate::platform::{IoError, Root, STATE_DIR_PREFIX};

/// Filename of the live keyring inside the root directory.
const KEYRING_FILE: &str = "keyring";

/// Filename of the temporary keyring staged before atomic rename.
const KEYRING_TEMP_FILE: &str = "keyring.tmp";

/// Filename of the durable pending Enclave key record inside the root directory.
const PENDING_FILE: &str = "enclave-pending";

/// Filename of the temporary pending Enclave key record staged before atomic rename.
const PENDING_TEMP_FILE: &str = "enclave-pending.tmp";

/// This type implements [`Root`] over a single directory using `std::fs`.
///
/// `DirRoot::open` checks that the root path is a real directory, takes an exclusive lock on
/// that directory with [`File::try_lock`] and holds the locked handle until the `DirRoot` drops.
/// `states` skips directory entries whose names are not valid UTF-8, and `erase_state` accepts
/// the exact same single-component `state-*` names that `states` returns. `read_keyring` and
/// `sync_keyring` refuse any `keyring` that is not a regular file. `write_temp` and `delete_temp`
/// inspect `keyring.tmp` with `symlink_metadata` and remove any existing entry (directories with
/// `remove_dir_all`, every other type with `remove_file`) before `write_temp` creates a
/// mode-`0o600` file on Unix.
///
/// A writer who swaps a regular `keyring` for a FIFO between the type check and `File::open` can
/// still block `read_keyring` or `sync_keyring`, because `std` offers no `O_NONBLOCK` without
/// `libc`. A writer of the root directory can already swap or erase those files directly.
#[derive(Debug)]
pub struct DirRoot {
    path: PathBuf,
    lock: File,
    session: u64,
}

impl DirRoot {
    /// Opens an existing store root directory `path` and takes its exclusive lock.
    ///
    /// Symlinks and non-directories fail with `InvalidInput`, and another holder's lock returns an
    /// [`IoError`] where [`IoError::is_in_use`] returns `true`. The exclusive lock stays held
    /// until this `DirRoot` drops.
    pub fn open(path: PathBuf) -> Result<Self, IoError> {
        let lock = lock_dir(&path)?;
        Ok(Self {
            path,
            lock,
            session: 0,
        })
    }

    /// Returns the root directory path.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for DirRoot {
    fn drop(&mut self) {
        // Unlocking explicitly before closing prevents a concurrently spawning child process from
        // holding the directory lock open until exec closes its O_CLOEXEC descriptors.
        let _ = self.lock.unlock();
    }
}

fn lock_dir(path: &Path) -> Result<File, IoError> {
    let lmeta = fs::symlink_metadata(path).map_err(|e| map_io("lock", e))?;
    if !lmeta.file_type().is_dir() {
        return Err(IoError::new("lock", io::ErrorKind::InvalidInput));
    }
    let dir = OpenOptions::new()
        .read(true)
        .open(path)
        .map_err(|e| map_io("lock", e))?;
    if !dir.metadata().map_err(|e| map_io("lock", e))?.is_dir() {
        return Err(IoError::new("lock", io::ErrorKind::InvalidInput));
    }
    match dir.try_lock() {
        Ok(()) => Ok(dir),
        Err(fs::TryLockError::WouldBlock) => Err(IoError::new("lock", io::ErrorKind::WouldBlock)),
        Err(fs::TryLockError::Error(err)) => Err(map_io("lock", err)),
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

fn require_regular_file(path: &Path, op: &'static str) -> Result<bool, IoError> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(err) => return Err(map_io(op, err)),
    };
    if !meta.file_type().is_file() {
        return Err(IoError::new(op, io::ErrorKind::InvalidInput));
    }
    Ok(true)
}

fn remove_temp_if_present(path: &Path, op: &'static str) -> Result<(), IoError> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(map_io(op, err)),
    };
    let res = if meta.file_type().is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    };
    match res {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(map_io(op, err)),
    }
}

fn create_temp_file(path: &Path, op: &'static str) -> Result<File, IoError> {
    remove_temp_if_present(path, op)?;
    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    opts.open(path).map_err(|e| map_io(op, e))
}

impl Root for DirRoot {
    fn read_keyring(&mut self) -> Result<Option<Vec<u8>>, IoError> {
        let path = self.path.join(KEYRING_FILE);
        if !require_regular_file(&path, "read_keyring")? {
            return Ok(None);
        }
        let file = File::open(&path).map_err(|err| map_io("read_keyring", err))?;
        let cap = (MAX_KEYRING_LEN + 1) as u64;
        let mut buf = Vec::new();
        file.take(cap)
            .read_to_end(&mut buf)
            .map_err(|err| map_io("read_keyring", err))?;
        Ok(Some(buf))
    }

    fn write_temp(&mut self, bytes: &[u8]) -> Result<(), IoError> {
        let mut file = create_temp_file(&self.path.join(KEYRING_TEMP_FILE), "write_temp")?;
        file.write_all(bytes).map_err(|e| map_io("write_temp", e))?;
        file.sync_all().map_err(|e| map_io("write_temp", e))
    }

    fn replace_keyring(&mut self) -> Result<(), IoError> {
        fs::rename(
            self.path.join(KEYRING_TEMP_FILE),
            self.path.join(KEYRING_FILE),
        )
        .map_err(|e| map_io("replace_keyring", e))
    }

    fn sync_root(&mut self) -> Result<(), IoError> {
        self.lock.sync_all().map_err(|e| map_io("sync_root", e))
    }

    fn sync_keyring(&mut self) -> Result<(), IoError> {
        let path = self.path.join(KEYRING_FILE);
        if !require_regular_file(&path, "sync_keyring")? {
            return Err(IoError::new("sync_keyring", io::ErrorKind::NotFound));
        }
        let file = File::open(&path).map_err(|e| map_io("sync_keyring", e))?;
        file.sync_all().map_err(|e| map_io("sync_keyring", e))
    }

    fn delete_temp(&mut self) -> Result<(), IoError> {
        remove_temp_if_present(&self.path.join(KEYRING_TEMP_FILE), "delete_temp")
    }

    fn states(&mut self) -> Result<Vec<String>, IoError> {
        let mut names = Vec::new();
        let entries = fs::read_dir(&self.path).map_err(|e| map_io("states", e))?;
        for entry in entries {
            let entry = entry.map_err(|e| map_io("states", e))?;
            if let Some(name) = entry.file_name().to_str() {
                if is_safe_state_name(name) {
                    names.push(name.to_string());
                }
            }
        }
        names.sort();
        Ok(names)
    }

    fn erase_state(&mut self, name: &str) -> Result<(), IoError> {
        if !is_safe_state_name(name) {
            return Err(IoError::new("erase_state", io::ErrorKind::InvalidInput));
        }
        let target = self.path.join(name);
        let meta = match fs::symlink_metadata(&target) {
            Ok(meta) => meta,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(err) => return Err(map_io("erase_state", err)),
        };
        let res = if meta.file_type().is_dir() {
            fs::remove_dir_all(&target)
        } else {
            fs::remove_file(&target)
        };
        res.map_err(|e| map_io("erase_state", e))
    }

    fn set_session(&mut self, session: u64) {
        self.session = session;
    }

    fn session(&self) -> u64 {
        self.session
    }

    fn read_pending(&mut self) -> Result<Option<Vec<u8>>, IoError> {
        let path = self.path.join(PENDING_FILE);
        if !require_regular_file(&path, "read_pending")? {
            return Ok(None);
        }
        let file = File::open(&path).map_err(|err| map_io("read_pending", err))?;
        let cap = (MAX_PENDING_LEN + 1) as u64;
        let mut buf = Vec::new();
        file.take(cap)
            .read_to_end(&mut buf)
            .map_err(|err| map_io("read_pending", err))?;
        Ok(Some(buf))
    }

    fn write_pending(&mut self, bytes: &[u8]) -> Result<(), IoError> {
        let tmp = self.path.join(PENDING_TEMP_FILE);
        let mut file = create_temp_file(&tmp, "write_pending")?;
        file.write_all(bytes)
            .map_err(|e| map_io("write_pending", e))?;
        file.sync_all().map_err(|e| map_io("write_pending", e))?;
        fs::rename(&tmp, self.path.join(PENDING_FILE)).map_err(|e| map_io("write_pending", e))?;
        self.lock.sync_all().map_err(|e| map_io("write_pending", e))
    }

    fn delete_pending(&mut self) -> Result<(), IoError> {
        remove_temp_if_present(&self.path.join(PENDING_FILE), "delete_pending")?;
        remove_temp_if_present(&self.path.join(PENDING_TEMP_FILE), "delete_pending")?;
        self.lock
            .sync_all()
            .map_err(|e| map_io("delete_pending", e))
    }
}
