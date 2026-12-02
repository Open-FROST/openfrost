//! This module keeps a nonce slot in a sealed file, for `frostsnap_core`'s nonce streams.
//!
//! `frostsnap_core` reads a slot on every lookup, so the value is cached in memory and the file is
//! read only once. A write goes to disk before it returns. `sign_ack` writes the slot, with the
//! signature shares in it, and reads it back before it hands the shares out, so a share leaves
//! the signer only once the nonce state it used is durable.

use super::seal::Sealer;
use super::OpenError;
use frostsnap_core::device_nonces::{NonceStreamSlot, SecretNonceSlot};
use frostsnap_core::Versioned;
use std::sync::Arc;
use zeroize::Zeroizing;

/// A `FileNonceSlot` is one of `frostsnap_core`'s nonce slots, kept in a sealed file in the state
/// directory.
pub struct FileNonceSlot {
    sealer: Arc<Sealer>,
    name: String,
    cached: Option<Versioned<SecretNonceSlot>>,
}

impl FileNonceSlot {
    /// `create` writes a new, unused slot to disk.
    pub(super) fn create(sealer: Arc<Sealer>, index: usize) -> std::io::Result<()> {
        let slot = FileNonceSlot {
            sealer,
            name: slot_name(index),
            cached: None,
        };
        slot.write(&None)
    }

    pub(super) fn open(sealer: Arc<Sealer>, index: usize) -> Result<Self, OpenError> {
        let name = slot_name(index);
        let plaintext = sealer.read(&name)?;
        let cached = decode(&plaintext).ok_or(OpenError::corrupt(&name))?;
        Ok(FileNonceSlot {
            sealer,
            name,
            cached,
        })
    }

    /// `write` seals `value` to disk. An unused slot is written as `None`.
    fn write(&self, value: &Option<Versioned<SecretNonceSlot>>) -> std::io::Result<()> {
        let plaintext = bincode::encode_to_vec(value, bincode::config::standard())
            .map_err(std::io::Error::other)?;
        self.sealer.write(&self.name, &Zeroizing::new(plaintext))
    }
}

fn slot_name(index: usize) -> String {
    format!("nonce-{index}")
}

impl NonceStreamSlot for FileNonceSlot {
    fn read_slot_versioned(&mut self) -> Option<Versioned<SecretNonceSlot>> {
        self.cached.clone()
    }

    /// The trait can't return an error, and a nonce state that isn't on disk must never be used,
    /// so a failed write ends the process.
    fn write_slot_versioned(&mut self, value: Versioned<&SecretNonceSlot>) {
        let value = Some(value.cloned());
        if let Err(e) = self.write(&value) {
            eprintln!("can't save nonce slot {}: {e}. Stopping.", self.name);
            std::process::abort();
        }
        self.cached = value;
    }
}

fn decode(plaintext: &[u8]) -> Option<Option<Versioned<SecretNonceSlot>>> {
    let (value, read) = bincode::decode_from_slice(plaintext, bincode::config::standard()).ok()?;
    (read == plaintext.len()).then_some(value)
}

/// The debug form shows which slot this is, never the slot's contents.
impl core::fmt::Debug for FileNonceSlot {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_tuple("FileNonceSlot").field(&self.name).finish()
    }
}
