//! Sealed generation state backend implementing [`ofw_keyslot::States`] and live atomic commits.

#![forbid(unsafe_code)]

use std::fs::{self, File};
use std::io::ErrorKind;
use std::path::PathBuf;
use std::sync::Arc;

use ofw_keyslot::{state_dir_name, RekeyClock, StateError, StateKey, States};
use ofw_secret::Secret;

use crate::entropy::{draw_nonce, OsEntropy};
#[cfg(test)]
use crate::fs_atomic::write_atomic_with_syncs;
use crate::fs_atomic::{read_capped_with_file, sync, write_atomic, AtomicWriteError};
use crate::fs_open::{is_umask_error, metadata_dev_ino, open_dir_hardened, open_or_make_dir};
use crate::fs_unix::unlink_at;
use crate::layout::{STATE_FILE, STATE_TEMP_FILE};
use crate::record::{WalletData, MAX_SEALED_FILE_BYTES};
use crate::seal::{seal_state, unseal_state};
use crate::{FormatError, StorageError};

/// The operation name that a failed state read reports.
const READ_STATE: &str = "read_state";

/// Result of attempting a live atomic write to `state-<active_gen>/state`.
pub(crate) enum LiveWriteErr {
    /// Failed before rename, so disk keeps the prior state and memory must roll back.
    PreRename(StorageError),
    /// Rename succeeded while post-rename `sync_all` failed, so memory stays aligned and writes lock out.
    PostRename,
}

/// Manages `<wallet_dir>/state-<state_gen>/state` under an active wiping 32-byte `StateKey`.
pub(crate) struct WalletStates {
    root_path: PathBuf,
    root_fd: Arc<File>,
    root_dev_ino: (u64, u64),
    pub(crate) data: WalletData,
    active_gen: Option<u64>,
    active_key: Option<Secret>,
    pending_rekey_clock: Option<RekeyClock>,
    poisoned: bool,
    umask_refused: bool,
    #[cfg(test)]
    fail_next_post_sync: bool,
    #[cfg(test)]
    fail_next_pre_sync: bool,
}

impl WalletStates {
    pub(crate) fn new(
        root_path: PathBuf,
        root_fd: Arc<File>,
        root_dev_ino: (u64, u64),
        clock: RekeyClock,
    ) -> Self {
        Self {
            root_path,
            root_fd,
            root_dev_ino,
            data: WalletData::new(clock),
            active_gen: None,
            active_key: None,
            pending_rekey_clock: None,
            poisoned: false,
            umask_refused: false,
            #[cfg(test)]
            fail_next_post_sync: false,
            #[cfg(test)]
            fail_next_pre_sync: false,
        }
    }

    pub(crate) fn set_pending_rekey_clock(&mut self, clock: Option<RekeyClock>) {
        self.pending_rekey_clock = clock;
    }

    pub(crate) fn is_poisoned(&self) -> bool {
        self.poisoned
    }

    /// Reports whether a umask cleared an owner bit of a new state folder or file since the last
    /// call.
    pub(crate) fn take_umask_refused(&mut self) -> bool {
        std::mem::take(&mut self.umask_refused)
    }

    /// Returns a state write's failure, and notes a umask that cleared an owner bit.
    fn failed(&mut self, umask: bool) -> StateError {
        self.umask_refused |= umask;
        StateError::Io
    }

    pub(crate) fn lock(&mut self) {
        self.active_key = None;
        self.active_gen = None;
        self.pending_rekey_clock = None;
        self.data.clear();
    }

    #[cfg(test)]
    pub(crate) fn active_key_mut(&mut self) -> Option<&mut Secret> {
        self.active_key.as_mut()
    }

    #[cfg(test)]
    pub(crate) fn set_fail_next_post_sync(&mut self, fail: bool) {
        self.fail_next_post_sync = fail;
    }

    #[cfg(test)]
    pub(crate) fn set_fail_next_pre_sync(&mut self, fail: bool) {
        self.fail_next_pre_sync = fail;
    }

    fn verify_root(&self) -> Result<(), ErrorKind> {
        let pmeta = fs::symlink_metadata(&self.root_path).map_err(|e| e.kind())?;
        let fmeta = self.root_fd.metadata().map_err(|e| e.kind())?;
        if !pmeta.file_type().is_dir()
            || metadata_dev_ino(&pmeta) != self.root_dev_ino
            || metadata_dev_ino(&fmeta) != self.root_dev_ino
        {
            return Err(ErrorKind::InvalidInput);
        }
        Ok(())
    }

    fn state_dir_path(&self, state_gen: u64) -> PathBuf {
        self.root_path.join(state_dir_name(state_gen))
    }

    /// Reads and unseals `state-<state_gen>/state`, keeping both descriptors and the redacted error.
    fn read_and_unseal(
        &self,
        state_gen: u64,
        key: &StateKey,
    ) -> Result<(WalletData, File, File), StorageError> {
        let io = |kind: ErrorKind| StorageError::Io(READ_STATE, kind);
        self.verify_root().map_err(io)?;
        let key_arr: &[u8; 32] = key
            .as_bytes()
            .try_into()
            .map_err(|_| StorageError::InvalidInput)?;
        let dir = self.state_dir_path(state_gen);
        let (dir_fd, _) = open_dir_hardened(&dir).map_err(|err| io(err.kind()))?;
        let state = dir.join(STATE_FILE);
        let (file, bytes) = read_capped_with_file(&state, MAX_SEALED_FILE_BYTES + 1)
            .map_err(io)?
            .ok_or(io(ErrorKind::NotFound))?;
        Ok((unseal_state(&bytes, state_gen, key_arr)?, file, dir_fd))
    }

    /// Adopts `state-<state_gen>` as the live state, keeping the redacted cause of a failure.
    ///
    /// Syncs `state` and its directory after unsealing so an unsynced restored file or an unsynced
    /// rename from a poisoned live write or crash is durable before open hands out the wallet.
    pub(crate) fn adopt_state(
        &mut self,
        state_gen: u64,
        key: &StateKey,
    ) -> Result<(), StorageError> {
        let (parsed, state_fd, dir_fd) = self.read_and_unseal(state_gen, key)?;
        let io = |err: std::io::Error| StorageError::Io("adopt_state", err.kind());
        // unlink_at accepts a missing entry. Every other failure must stop adoption.
        unlink_at(&dir_fd, STATE_TEMP_FILE, false).map_err(io)?;
        sync(&state_fd).map_err(io)?;
        sync(&dir_fd).map_err(io)?;
        let mut key_copy = Secret::try_with_capacity(32).map_err(|_| FormatError::Capacity)?;
        key_copy
            .push_bytes(key.as_bytes())
            .map_err(|_| FormatError::Capacity)?;
        self.data = parsed;
        self.active_gen = Some(state_gen);
        self.active_key = Some(key_copy);
        self.pending_rekey_clock = None;
        self.poisoned = false;
        Ok(())
    }

    /// Seals `self.data` and atomically replaces the active generation's `state` file.
    pub(crate) fn commit_live(&mut self) -> Result<(), LiveWriteErr> {
        if self.poisoned {
            return Err(LiveWriteErr::PreRename(StorageError::Poisoned));
        }
        let state_gen = self
            .active_gen
            .ok_or(LiveWriteErr::PreRename(StorageError::Locked))?;
        let key_sec = self
            .active_key
            .as_ref()
            .ok_or(LiveWriteErr::PreRename(StorageError::Locked))?;
        let key_arr: &[u8; 32] = key_sec
            .as_bytes()
            .try_into()
            .map_err(|_| LiveWriteErr::PreRename(StorageError::Locked))?;
        let nonce = draw_nonce(&mut OsEntropy).map_err(LiveWriteErr::PreRename)?;
        let sealed = seal_state(&self.data, None, state_gen, key_arr, nonce)
            .map_err(LiveWriteErr::PreRename)?;
        self.write_sealed_live(state_gen, &sealed)
    }

    fn write_sealed_live(&mut self, state_gen: u64, sealed: &[u8]) -> Result<(), LiveWriteErr> {
        self.verify_root()
            .map_err(|k| LiveWriteErr::PreRename(StorageError::Io("verify_root", k)))?;
        let dir = self.state_dir_path(state_gen);
        let (dir_fd, _) = open_dir_hardened(&dir)
            .map_err(|e| LiveWriteErr::PreRename(StorageError::Io("open_state_dir", e.kind())))?;
        let (target, temp) = (dir.join(STATE_FILE), dir.join(STATE_TEMP_FILE));
        match self.run_atomic_write(&dir_fd, &target, &temp, sealed) {
            Ok(()) => Ok(()),
            Err(AtomicWriteError::Umask) => {
                Err(LiveWriteErr::PreRename(StorageError::RestrictiveUmask))
            }
            Err(AtomicWriteError::PreRename(kind)) => Err(LiveWriteErr::PreRename(
                StorageError::Io("write_state", kind),
            )),
            Err(AtomicWriteError::PostRename(_)) => {
                self.poisoned = true;
                Err(LiveWriteErr::PostRename)
            }
        }
    }

    fn run_atomic_write(
        &mut self,
        dir_fd: &File,
        target: &std::path::Path,
        temp: &std::path::Path,
        sealed: &[u8],
    ) -> Result<(), AtomicWriteError> {
        #[cfg(test)]
        if self.fail_next_pre_sync {
            self.fail_next_pre_sync = false;
            return write_atomic_with_syncs(
                dir_fd,
                target,
                temp,
                sealed,
                |_| Err(std::io::Error::from(ErrorKind::WriteZero)),
                sync,
            );
        }
        #[cfg(test)]
        if self.fail_next_post_sync {
            self.fail_next_post_sync = false;
            return write_atomic_with_syncs(dir_fd, target, temp, sealed, sync, |_| {
                Err(std::io::Error::from(ErrorKind::Interrupted))
            });
        }
        write_atomic(dir_fd, target, temp, sealed)
    }
}

impl States for WalletStates {
    fn write(&mut self, state_gen: u64, key: &StateKey) -> Result<(), StateError> {
        self.verify_root().map_err(|_| StateError::Io)?;
        let key_arr: &[u8; 32] = key.as_bytes().try_into().map_err(|_| StateError::Corrupt)?;
        let nonce = draw_nonce(&mut OsEntropy).map_err(|_| StateError::Unavailable)?;
        let sealed = seal_state(
            &self.data,
            self.pending_rekey_clock,
            state_gen,
            key_arr,
            nonce,
        )
        .map_err(|_| StateError::Io)?;
        let dir = self.state_dir_path(state_gen);
        let dir_fd = open_or_make_dir(&dir).map_err(|e| self.failed(is_umask_error(&e)))?;
        let (target, temp) = (dir.join(STATE_FILE), dir.join(STATE_TEMP_FILE));
        write_atomic(&dir_fd, &target, &temp, &sealed)
            .map_err(|e| self.failed(e == AtomicWriteError::Umask))?;
        sync(&self.root_fd).map_err(|_| StateError::Io)
    }

    fn check(&mut self, state_gen: u64, key: &StateKey) -> Result<(), StateError> {
        let (parsed, _, _) = self
            .read_and_unseal(state_gen, key)
            .map_err(to_state_error)?;
        drop(parsed);
        Ok(())
    }

    fn adopt(&mut self, state_gen: u64, key: &StateKey) -> Result<(), StateError> {
        self.adopt_state(state_gen, key).map_err(to_state_error)
    }
}

/// Narrows a state failure to `ofw-keyslot`'s three classes. A missing state counts as corrupt,
/// because the keyring names a state directory that must exist.
fn to_state_error(err: StorageError) -> StateError {
    match err {
        StorageError::Io(_, ErrorKind::NotFound) => StateError::Corrupt,
        StorageError::Io(..) => StateError::Io,
        StorageError::Format(FormatError::Capacity) => StateError::Unavailable,
        _ => StateError::Corrupt,
    }
}
