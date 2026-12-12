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
use crate::fs_atomic::{read_capped, write_atomic, AtomicWriteError};
use crate::fs_unix::{create_dir_0700, open_dir_hardened};
use crate::record::{WalletData, MAX_SEALED_FILE_BYTES};
use crate::seal::{seal_state, unseal_state};
use crate::StorageError;

const STATE_FILE: &str = "state";
const STATE_TEMP_FILE: &str = "state.tmp";

/// Result of attempting a live atomic write to `state-<active_gen>/state`.
pub(crate) enum LiveWriteErr {
    /// Failed before rename; disk still holds the prior state and memory must roll back.
    PreRename(StorageError),
    /// Rename succeeded but post-rename `sync_all` failed; memory stays aligned and writes lock out.
    PostRename,
}

/// Manages `<wallet_dir>/state-<state_gen>/state` under an active wiping 32-byte `StateKey`.
pub(crate) struct WalletStates {
    root_path: PathBuf,
    root_fd: Arc<File>,
    pub(crate) data: WalletData,
    active_gen: Option<u64>,
    active_key: Option<Secret>,
    pending_rekey_clock: Option<RekeyClock>,
    poisoned: bool,
    #[cfg(test)]
    fail_next_post_sync: bool,
}

impl WalletStates {
    pub(crate) fn new(root_path: PathBuf, root_fd: Arc<File>, clock: RekeyClock) -> Self {
        Self {
            root_path,
            root_fd,
            data: WalletData::new(clock),
            active_gen: None,
            active_key: None,
            pending_rekey_clock: None,
            poisoned: false,
            #[cfg(test)]
            fail_next_post_sync: false,
        }
    }

    pub(crate) fn set_pending_rekey_clock(&mut self, clock: Option<RekeyClock>) {
        self.pending_rekey_clock = clock;
    }

    pub(crate) fn is_poisoned(&self) -> bool {
        self.poisoned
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

    fn state_dir_path(&self, state_gen: u64) -> PathBuf {
        self.root_path.join(state_dir_name(state_gen))
    }

    fn read_and_unseal(&self, state_gen: u64, key: &StateKey) -> Result<WalletData, StateError> {
        let key_arr: &[u8; 32] = key.as_bytes().try_into().map_err(|_| StateError::Corrupt)?;
        let path = self.state_dir_path(state_gen).join(STATE_FILE);
        let bytes = read_capped(&path, MAX_SEALED_FILE_BYTES + 1)
            .map_err(|_| StateError::Io)?
            .ok_or(StateError::Corrupt)?;
        unseal_state(&bytes, state_gen, key_arr).map_err(|_| StateError::Corrupt)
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
        let nonce = draw_nonce(OsEntropy::fill_bytes).map_err(LiveWriteErr::PreRename)?;
        let sealed = seal_state(&self.data, None, state_gen, key_arr, nonce)
            .map_err(LiveWriteErr::PreRename)?;
        self.write_sealed_live(state_gen, &sealed)
    }

    fn write_sealed_live(&mut self, state_gen: u64, sealed: &[u8]) -> Result<(), LiveWriteErr> {
        let dir = self.state_dir_path(state_gen);
        let (dir_fd, _) = open_dir_hardened(&dir)
            .map_err(|e| LiveWriteErr::PreRename(StorageError::Io("open_state_dir", e.kind())))?;
        let target = dir.join(STATE_FILE);
        let temp = dir.join(STATE_TEMP_FILE);
        let res = self.run_atomic_write(&dir_fd, &target, &temp, sealed);
        match res {
            Ok(()) => Ok(()),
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
        if self.fail_next_post_sync {
            self.fail_next_post_sync = false;
            return write_atomic_with_syncs(dir_fd, target, temp, sealed, File::sync_all, |_| {
                Err(std::io::Error::from(ErrorKind::Interrupted))
            });
        }
        write_atomic(dir_fd, target, temp, sealed)
    }
}

fn ensure_state_dir(dir: &std::path::Path) -> Result<File, StateError> {
    if let Err(err) = fs::symlink_metadata(dir) {
        if err.kind() == ErrorKind::NotFound {
            create_dir_0700(dir).map_err(|_| StateError::Io)?;
        } else {
            return Err(StateError::Io);
        }
    }
    let (fd, _) = open_dir_hardened(dir).map_err(|_| StateError::Io)?;
    Ok(fd)
}

impl States for WalletStates {
    fn write(&mut self, state_gen: u64, key: &StateKey) -> Result<(), StateError> {
        let key_arr: &[u8; 32] = key.as_bytes().try_into().map_err(|_| StateError::Corrupt)?;
        let nonce = draw_nonce(OsEntropy::fill_bytes).map_err(|_| StateError::Unavailable)?;
        let sealed = seal_state(
            &self.data,
            self.pending_rekey_clock,
            state_gen,
            key_arr,
            nonce,
        )
        .map_err(|_| StateError::Io)?;
        let dir = self.state_dir_path(state_gen);
        let dir_fd = ensure_state_dir(&dir)?;
        write_atomic(
            &dir_fd,
            &dir.join(STATE_FILE),
            &dir.join(STATE_TEMP_FILE),
            &sealed,
        )
        .map_err(|_| StateError::Io)?;
        self.root_fd.sync_all().map_err(|_| StateError::Io)
    }

    fn check(&mut self, state_gen: u64, key: &StateKey) -> Result<(), StateError> {
        let parsed = self.read_and_unseal(state_gen, key)?;
        drop(parsed);
        Ok(())
    }

    fn adopt(&mut self, state_gen: u64, key: &StateKey) -> Result<(), StateError> {
        let parsed = self.read_and_unseal(state_gen, key)?;
        let mut key_copy = Secret::try_with_capacity(32).map_err(|_| StateError::Unavailable)?;
        key_copy
            .push_bytes(key.as_bytes())
            .map_err(|_| StateError::Unavailable)?;
        self.data = parsed;
        self.active_gen = Some(state_gen);
        self.active_key = Some(key_copy);
        self.pending_rekey_clock = None;
        self.poisoned = false;
        Ok(())
    }
}
