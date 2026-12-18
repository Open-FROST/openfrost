//! Scoped secrets, opaque configuration blobs and append-only event log operations.

#![forbid(unsafe_code)]

use ofw_secret::Secret;

use crate::record::{
    unix_to_clock, AppendedEvent, RecordKey, WalletData, MAX_CONFIGS, MAX_CONFIGS_SECTION_BYTES,
    MAX_CONFIG_VALUE_BYTES, MAX_EVENTS, MAX_EVENTS_SECTION_BYTES, MAX_EVENT_PAYLOAD_BYTES,
    MAX_SECRETS, MAX_SECRET_VALUE_BYTES,
};
use crate::states::LiveWriteErr;
use crate::wallet_ops::restore_map;
use crate::wallet_session::OpenedWallet;
use crate::{FormatError, StorageError};

impl OpenedWallet {
    /// Returns a borrowed reference to a stored scoped secret (`Secret`), if present.
    pub fn secret(&self, key: &RecordKey) -> Option<&Secret> {
        self.states.data.secrets.get(key).map(|(_, s)| s)
    }

    /// Atomically stores or replaces a scoped secret (`<= 4 KiB`), wiping any replaced secret.
    pub fn put_secret(
        &mut self,
        key: RecordKey,
        value: Secret,
        now_unix: u64,
    ) -> Result<(), StorageError> {
        self.require_writable()?;
        if value.len() > MAX_SECRET_VALUE_BYTES {
            return Err(FormatError::LimitExceeded.into());
        }
        if !self.states.data.secrets.contains_key(&key)
            && self.states.data.secrets.len() >= MAX_SECRETS
        {
            return Err(FormatError::LimitExceeded.into());
        }
        let (prev_clock, prev_next, seq) = self.begin_seq_write(now_unix)?;
        let prev = self.states.data.secrets.insert(key.clone(), (seq, value));
        match self.states.commit_live() {
            Ok(()) => Ok(()),
            Err(LiveWriteErr::PreRename(err)) => {
                restore_map(&mut self.states.data.secrets, &key, prev);
                self.rollback_seq_meta(prev_clock, prev_next);
                Err(err)
            }
            Err(LiveWriteErr::PostRename) => Err(StorageError::Poisoned),
        }
    }

    /// Atomically removes and wipes a scoped secret, returning whether an entry was present.
    pub fn remove_secret(&mut self, key: &RecordKey, now_unix: u64) -> Result<bool, StorageError> {
        self.require_writable()?;
        let Some(prev) = self.states.data.secrets.remove(key) else {
            return Ok(false);
        };
        let prev_clock = self.states.data.rekey_clock;
        self.states
            .data
            .rekey_clock
            .observe(unix_to_clock(now_unix).0);
        match self.states.commit_live() {
            Ok(()) => Ok(true),
            Err(LiveWriteErr::PreRename(err)) => {
                self.states.data.secrets.insert(key.clone(), prev);
                self.states.data.rekey_clock = prev_clock;
                Err(err)
            }
            Err(LiveWriteErr::PostRename) => Err(StorageError::Poisoned),
        }
    }

    /// Returns a stored non-secret configuration blob for `key`, if present.
    pub fn config(&self, key: &RecordKey) -> Option<&[u8]> {
        self.states.data.configs.get(key).map(|(_, v)| v.as_slice())
    }

    fn check_config_budget(&self, key: &RecordKey, val_len: usize) -> Result<(), StorageError> {
        if val_len > MAX_CONFIG_VALUE_BYTES {
            return Err(FormatError::LimitExceeded.into());
        }
        let existing_len = self
            .states
            .data
            .configs
            .get(key)
            .map(|(_, v)| WalletData::keyed_record_encoded_len(key, v.len()));
        if existing_len.is_none() && self.states.data.configs.len() >= MAX_CONFIGS {
            return Err(FormatError::LimitExceeded.into());
        }
        let used = self.states.data.configs_encoded_bytes() - existing_len.unwrap_or(0);
        let added = WalletData::keyed_record_encoded_len(key, val_len);
        if used.saturating_add(added) > MAX_CONFIGS_SECTION_BYTES {
            return Err(FormatError::LimitExceeded.into());
        }
        Ok(())
    }

    /// Atomically stores or replaces a non-secret configuration blob (`<= 64 KiB`, `<= 1 MiB` total).
    pub fn put_config(
        &mut self,
        key: RecordKey,
        value: Vec<u8>,
        now_unix: u64,
    ) -> Result<(), StorageError> {
        self.require_writable()?;
        self.check_config_budget(&key, value.len())?;
        let (prev_clock, prev_next, seq) = self.begin_seq_write(now_unix)?;
        let prev = self.states.data.configs.insert(key.clone(), (seq, value));
        match self.states.commit_live() {
            Ok(()) => Ok(()),
            Err(LiveWriteErr::PreRename(err)) => {
                restore_map(&mut self.states.data.configs, &key, prev);
                self.rollback_seq_meta(prev_clock, prev_next);
                Err(err)
            }
            Err(LiveWriteErr::PostRename) => Err(StorageError::Poisoned),
        }
    }

    /// Atomically removes a stored non-secret configuration blob.
    pub fn remove_config(
        &mut self,
        key: &RecordKey,
        now_unix: u64,
    ) -> Result<Option<Vec<u8>>, StorageError> {
        self.require_writable()?;
        let Some((seq, val)) = self.states.data.configs.remove(key) else {
            return Ok(None);
        };
        let prev_clock = self.states.data.rekey_clock;
        self.states
            .data
            .rekey_clock
            .observe(unix_to_clock(now_unix).0);
        match self.states.commit_live() {
            Ok(()) => Ok(Some(val)),
            Err(LiveWriteErr::PreRename(err)) => {
                self.states.data.configs.insert(key.clone(), (seq, val));
                self.states.data.rekey_clock = prev_clock;
                Err(err)
            }
            Err(LiveWriteErr::PostRename) => Err(StorageError::Poisoned),
        }
    }

    /// Returns all retained append-only log entries in monotonic sequence order.
    pub fn events(&self) -> &[AppendedEvent] {
        &self.states.data.events
    }

    fn check_event_budget(&self, topic: &RecordKey, len: usize) -> Result<(), StorageError> {
        let added = WalletData::keyed_record_encoded_len(topic, len);
        let used = self.states.data.events_encoded_bytes();
        if len > MAX_EVENT_PAYLOAD_BYTES
            || self.states.data.events.len() >= MAX_EVENTS
            || used.saturating_add(added) > MAX_EVENTS_SECTION_BYTES
        {
            return Err(FormatError::LimitExceeded.into());
        }
        Ok(())
    }

    /// Atomically appends an event (`<= 64 KiB`, `<= 4,096` entries, `<= 768 KiB` total) and returns its sequence ID.
    pub fn append_event(
        &mut self,
        topic: RecordKey,
        payload: Vec<u8>,
        now_unix: u64,
    ) -> Result<u64, StorageError> {
        self.require_writable()?;
        self.check_event_budget(&topic, payload.len())?;
        let (prev_clock, prev_next, seq) = self.begin_seq_write(now_unix)?;
        self.states.data.events.push(AppendedEvent {
            seq,
            topic,
            payload,
        });
        match self.states.commit_live() {
            Ok(()) => Ok(seq),
            Err(LiveWriteErr::PreRename(err)) => {
                self.states.data.events.pop();
                self.rollback_seq_meta(prev_clock, prev_next);
                Err(err)
            }
            Err(LiveWriteErr::PostRename) => Err(StorageError::Poisoned),
        }
    }

    /// Atomically prunes retained events with `seq < min_seq` to reclaim log space, returning count removed.
    pub fn prune_events_before(
        &mut self,
        min_seq: u64,
        now_unix: u64,
    ) -> Result<usize, StorageError> {
        self.require_writable()?;
        let cut = self.states.data.events.partition_point(|e| e.seq < min_seq);
        if cut == 0 {
            return Ok(0);
        }
        let prev_clock = self.states.data.rekey_clock;
        self.states
            .data
            .rekey_clock
            .observe(unix_to_clock(now_unix).0);
        let removed: Vec<AppendedEvent> = self.states.data.events.drain(..cut).collect();
        match self.states.commit_live() {
            Ok(()) => Ok(removed.len()),
            Err(LiveWriteErr::PreRename(err)) => {
                self.states.data.events.splice(0..0, removed);
                self.states.data.rekey_clock = prev_clock;
                Err(err)
            }
            Err(LiveWriteErr::PostRename) => Err(StorageError::Poisoned),
        }
    }
}
