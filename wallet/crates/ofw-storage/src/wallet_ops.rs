//! Unlocked wallet lock/clock/snapshot/TLS-pin accessors and atomic mutations.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use ofw_keyslot::RekeyClock;
use ofw_secret::Secret;
use ofw_tls::{CertPin, PinTarget};

use crate::pins::WalletPinStore;
use crate::record::{unix_to_clock, MAX_SNAPSHOT_BYTES, MAX_TLS_PINS};
use crate::root::HardenedRoot;
use crate::snapshot::WalletSnapshotStore;
use crate::states::LiveWriteErr;
use crate::wallet_session::OpenedWallet;
use crate::{FormatError, StorageError};

pub(crate) fn restore_map<K: Ord + Clone, V>(map: &mut BTreeMap<K, V>, key: &K, prev: Option<V>) {
    match prev {
        Some(old) => {
            map.insert(key.clone(), old);
        }
        None => {
            map.remove(key);
        }
    }
}

impl OpenedWallet {
    pub(crate) fn require_writable(&self) -> Result<(), StorageError> {
        if self.is_locked() {
            return Err(StorageError::Locked);
        }
        if self.states.is_poisoned() {
            return Err(StorageError::Poisoned);
        }
        Ok(())
    }

    /// Drops the keyslot session, active state key and every scoped secret so memory wipes at once.
    pub fn lock(&mut self) {
        self.store = None;
        self.states.lock();
    }

    /// Locks the session and hands back its directory lock.
    pub(crate) fn into_root(mut self) -> HardenedRoot {
        self.lock();
        self.root
    }

    /// Returns the stored re-key timer record, which the last explicit re-key wrote, or `None`
    /// when locked.
    pub fn rekey_clock(&self) -> Option<RekeyClock> {
        (!self.is_locked()).then_some(self.states.data.rekey_clock)
    }

    /// Returns the latest canonical wallet snapshot bytes, if any.
    pub fn snapshot(&self) -> Option<&[u8]> {
        self.states
            .data
            .snapshot
            .as_ref()
            .map(|(_, s)| s.as_bytes())
    }

    /// Atomically persists raw snapshot bytes (`<= 16 MiB`) and observes `now_unix`.
    ///
    /// This crate-internal helper checks no wallet identity; callers must enforce identity
    /// through [`WalletSnapshotStore`] before writing.
    pub(crate) fn save_snapshot(
        &mut self,
        bytes: &[u8],
        now_unix: u64,
    ) -> Result<(), StorageError> {
        self.require_writable()?;
        if bytes.len() > MAX_SNAPSHOT_BYTES {
            return Err(FormatError::LimitExceeded.into());
        }
        let mut next = Secret::try_with_capacity(bytes.len()).map_err(|_| FormatError::Capacity)?;
        next.push_bytes(bytes).map_err(|_| FormatError::Capacity)?;
        let (prev_clock, prev_next) = (self.states.data.rekey_clock, self.states.data.next_seq);
        let seq = self.states.data.alloc_seq()?;
        self.states
            .data
            .rekey_clock
            .observe(unix_to_clock(now_unix).0);
        let prev = self.states.data.snapshot.replace((seq, next));
        match self.states.commit_live() {
            Ok(()) => Ok(()),
            Err(LiveWriteErr::PreRename(err)) => {
                self.states.data.snapshot = prev;
                self.states.data.rekey_clock = prev_clock;
                self.states.data.next_seq = prev_next;
                Err(err)
            }
            Err(LiveWriteErr::PostRename) => Err(StorageError::Poisoned),
        }
    }

    /// Returns all recorded TLS certificate pins ordered by target.
    pub fn pins(&self) -> &BTreeMap<PinTarget, CertPin> {
        &self.states.data.pins
    }

    pub(crate) fn begin_seq_write(
        &mut self,
        now_unix: u64,
    ) -> Result<(RekeyClock, u64, u64), StorageError> {
        let prev_clock = self.states.data.rekey_clock;
        let prev_next = self.states.data.next_seq;
        let seq = self.states.data.alloc_seq()?;
        self.states
            .data
            .rekey_clock
            .observe(unix_to_clock(now_unix).0);
        Ok((prev_clock, prev_next, seq))
    }

    pub(crate) fn rollback_seq_meta(&mut self, prev_clock: RekeyClock, prev_next: u64) {
        self.states.data.rekey_clock = prev_clock;
        self.states.data.next_seq = prev_next;
    }

    /// Atomically sets or rotates the TLS certificate pin for `target`.
    pub fn set_pin(
        &mut self,
        target: PinTarget,
        pin: CertPin,
        now_unix: u64,
    ) -> Result<(), StorageError> {
        self.require_writable()?;
        if !self.states.data.pins.contains_key(&target)
            && self.states.data.pins.len() >= MAX_TLS_PINS
        {
            return Err(FormatError::LimitExceeded.into());
        }
        let (prev_clock, prev_next, seq) = self.begin_seq_write(now_unix)?;
        let prev_pin = self.states.data.pins.insert(target.clone(), pin);
        let prev_seq = self.states.data.pin_seqs.insert(target.clone(), seq);
        match self.states.commit_live() {
            Ok(()) => Ok(()),
            Err(LiveWriteErr::PreRename(err)) => {
                restore_map(&mut self.states.data.pins, &target, prev_pin);
                restore_map(&mut self.states.data.pin_seqs, &target, prev_seq);
                self.rollback_seq_meta(prev_clock, prev_next);
                Err(err)
            }
            Err(LiveWriteErr::PostRename) => Err(StorageError::Poisoned),
        }
    }

    /// Atomically removes any stored TLS certificate pin for `target`.
    pub fn remove_pin(
        &mut self,
        target: &PinTarget,
        now_unix: u64,
    ) -> Result<Option<CertPin>, StorageError> {
        self.require_writable()?;
        let Some(prev_pin) = self.states.data.pins.remove(target) else {
            return Ok(None);
        };
        let prev_seq = self.states.data.pin_seqs.remove(target);
        let prev_clock = self.states.data.rekey_clock;
        self.states
            .data
            .rekey_clock
            .observe(unix_to_clock(now_unix).0);
        match self.states.commit_live() {
            Ok(()) => Ok(Some(prev_pin)),
            Err(LiveWriteErr::PreRename(err)) => {
                self.states.data.pins.insert(target.clone(), prev_pin);
                if let Some(seq) = prev_seq {
                    self.states.data.pin_seqs.insert(target.clone(), seq);
                }
                self.states.data.rekey_clock = prev_clock;
                Err(err)
            }
            Err(LiveWriteErr::PostRename) => Err(StorageError::Poisoned),
        }
    }

    /// Borrows this wallet as a persistent [`ofw_tls::PinStore`] using timestamp `now_unix`.
    pub fn pin_store(&mut self, now_unix: u64) -> WalletPinStore<'_> {
        WalletPinStore::new(self, now_unix)
    }

    /// Borrows this wallet as a persistent [`ofw_wallet::WalletStore`] using timestamp `now_unix`.
    pub fn wallet_store(&mut self, now_unix: u64) -> WalletSnapshotStore<'_> {
        WalletSnapshotStore::new(self, now_unix)
    }
}
