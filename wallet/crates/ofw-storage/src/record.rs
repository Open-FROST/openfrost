//! Typed wallet state records, validated record keys and redacted in-memory `WalletData`.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fmt;

use ofw_keyslot::RekeyClock;
use ofw_secret::Secret;
use ofw_tls::{CertPin, PinTarget};

use crate::FormatError;

/// Maximum byte length of a validated [`RecordKey`].
pub const MAX_RECORD_KEY_LEN: usize = 64;

/// Maximum canonical wallet snapshot size in bytes (16 MiB, matching `ofw-wallet`).
pub const MAX_SNAPSHOT_BYTES: usize = 16 * 1024 * 1024;

/// Maximum number of recorded TLS certificate pins.
pub const MAX_TLS_PINS: usize = 256;

/// Maximum byte length of one scoped secret value (4 KiB).
pub const MAX_SECRET_VALUE_BYTES: usize = 4 * 1024;

/// Maximum number of scoped secret keys.
pub const MAX_SECRETS: usize = 32;

/// Maximum byte length of one opaque configuration blob (64 KiB).
pub const MAX_CONFIG_VALUE_BYTES: usize = 64 * 1024;

/// Maximum number of opaque configuration keys.
pub const MAX_CONFIGS: usize = 64;

/// Maximum byte length of one appended event payload (64 KiB).
pub const MAX_EVENT_PAYLOAD_BYTES: usize = 64 * 1024;

/// Maximum number of retained append-only log entries.
pub const MAX_EVENTS: usize = 4_096;

/// Maximum encoded `OFWL` v1 plaintext size in bytes (18 MiB).
pub const MAX_PLAINTEXT_BYTES: usize = 18 * 1024 * 1024;

/// Maximum on-disk `OFWS` v1 sealed state file size in bytes.
pub const MAX_SEALED_FILE_BYTES: usize = MAX_PLAINTEXT_BYTES + 64;

/// Maximum total live records in one `OFWL` v1 log.
pub(crate) const MAX_RECORDS: usize = 1 + MAX_TLS_PINS + MAX_SECRETS + MAX_CONFIGS + MAX_EVENTS;

/// Validated ASCII identifier (`1..=64` bytes from `[a-z0-9_.-]`) for secrets, configs and topics.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RecordKey(String);

impl RecordKey {
    /// Parses and validates a record key from ASCII `[a-z0-9_.-]`.
    pub fn parse(raw: &str) -> Result<Self, FormatError> {
        let bytes = raw.as_bytes();
        if bytes.is_empty()
            || bytes.len() > MAX_RECORD_KEY_LEN
            || !bytes.iter().all(|b| {
                b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'.' | b'-')
            })
        {
            return Err(FormatError::InvalidKey);
        }
        Ok(Self(raw.to_owned()))
    }

    /// Returns the validated ASCII key slice.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for RecordKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// One retained append-only wallet log event with its monotonic sequence number.
#[derive(Clone, PartialEq, Eq)]
pub struct AppendedEvent {
    /// Monotonic sequence number assigned when this event was appended (`>= 1`).
    pub seq: u64,
    /// Validated topic identifier for this event.
    pub topic: RecordKey,
    /// Opaque event payload bytes (`<= 64 KiB`).
    pub payload: Vec<u8>,
}

impl fmt::Debug for AppendedEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AppendedEvent")
            .field("seq", &self.seq)
            .field("topic", &self.topic)
            .field("payload_len", &self.payload.len())
            .finish()
    }
}

/// Decrypted in-memory state of one wallet generation.
pub(crate) struct WalletData {
    pub(crate) rekey_clock: RekeyClock,
    pub(crate) next_seq: u64,
    pub(crate) snapshot: Option<(u64, Vec<u8>)>,
    pub(crate) pins: BTreeMap<PinTarget, CertPin>,
    pub(crate) pin_seqs: BTreeMap<PinTarget, u64>,
    pub(crate) secrets: BTreeMap<RecordKey, (u64, Secret)>,
    pub(crate) configs: BTreeMap<RecordKey, (u64, Vec<u8>)>,
    pub(crate) events: Vec<AppendedEvent>,
}

impl fmt::Debug for WalletData {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WalletData")
            .field("next_seq", &self.next_seq)
            .field("has_snapshot", &self.snapshot.is_some())
            .field("pins", &self.pins.len())
            .field("secrets", &self.secrets.len())
            .field("configs", &self.configs.len())
            .field("events", &self.events.len())
            .finish()
    }
}

impl WalletData {
    /// Creates an empty wallet state initialized with `rekey_clock` and `next_seq = 1`.
    pub(crate) fn new(rekey_clock: RekeyClock) -> Self {
        Self {
            rekey_clock,
            next_seq: 1,
            snapshot: None,
            pins: BTreeMap::new(),
            pin_seqs: BTreeMap::new(),
            secrets: BTreeMap::new(),
            configs: BTreeMap::new(),
            events: Vec::new(),
        }
    }

    /// Allocates the next strictly increasing sequence number, refusing wrap at `u64::MAX`.
    pub(crate) fn alloc_seq(&mut self) -> Result<u64, FormatError> {
        let seq = self.next_seq;
        self.next_seq = seq.checked_add(1).ok_or(FormatError::BadSequence)?;
        Ok(seq)
    }

    /// Drops and wipes every secret and clears all in-memory state records.
    pub(crate) fn clear(&mut self) {
        self.secrets.clear();
        self.snapshot = None;
        self.pins.clear();
        self.pin_seqs.clear();
        self.configs.clear();
        self.events.clear();
        self.next_seq = 1;
    }
}

/// Converts a Unix timestamp in seconds into `(seconds_i64, utc_day_u32)` for [`RekeyClock`].
pub(crate) fn unix_to_clock(now_unix: u64) -> (i64, u32) {
    let secs = i64::try_from(now_unix).unwrap_or(i64::MAX);
    let day = u32::try_from(secs / ofw_keyslot::SECONDS_PER_DAY).unwrap_or(u32::MAX);
    (secs, day)
}
