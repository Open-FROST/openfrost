//! Persistent [`ofw_wallet::WalletStore`] adapter backed by an [`OpenedWallet`].

#![forbid(unsafe_code)]

use std::fmt;

use ofw_wallet::{WalletDescriptor, WalletNetwork, WalletState, WalletStore, SNAPSHOT_VERSION};

use crate::record::MAX_SNAPSHOT_BYTES;
use crate::wallet_session::OpenedWallet;
use crate::{FormatError, StorageError};

const SNAPSHOT_MAGIC: &[u8; 4] = b"OFWS";
const U32_FIELD_BYTES: usize = 4;
const MIN_SNAPSHOT_HEADER_BYTES: usize = SNAPSHOT_MAGIC.len() + U32_FIELD_BYTES;

/// Owns a temporary plaintext byte vector and wipes it on drop, including during unwinds.
struct WipingVec(Vec<u8>);

impl Drop for WipingVec {
    fn drop(&mut self) {
        ofw_secret::wipe(&mut self.0);
    }
}

struct HeaderCursor<'a>(&'a [u8]);

impl<'a> HeaderCursor<'a> {
    fn take(&mut self, len: usize) -> Result<&'a [u8], FormatError> {
        let (head, tail) = self.0.split_at_checked(len).ok_or(FormatError::Truncated)?;
        self.0 = tail;
        Ok(head)
    }

    fn read_u32(&mut self) -> Result<u32, FormatError> {
        let raw: [u8; U32_FIELD_BYTES] = self
            .take(U32_FIELD_BYTES)?
            .try_into()
            .map_err(|_| FormatError::Truncated)?;
        Ok(u32::from_le_bytes(raw))
    }

    fn read_text(&mut self) -> Result<&'a str, FormatError> {
        let len = usize::try_from(self.read_u32()?).map_err(|_| FormatError::Truncated)?;
        std::str::from_utf8(self.take(len)?).map_err(|_| FormatError::InvalidSnapshot)
    }
}

/// Parses and checks the canonical `(network, descriptor)` prefix of an `ofw-wallet` snapshot.
fn read_snapshot_identity(bytes: &[u8]) -> Result<(WalletNetwork, WalletDescriptor), FormatError> {
    if bytes.len() > MAX_SNAPSHOT_BYTES {
        return Err(FormatError::TooLarge);
    }
    if bytes.len() < MIN_SNAPSHOT_HEADER_BYTES {
        return Err(FormatError::TooShort);
    }
    let mut cur = HeaderCursor(bytes);
    if cur.take(SNAPSHOT_MAGIC.len())? != SNAPSHOT_MAGIC {
        return Err(FormatError::BadMagic);
    }
    if cur.read_u32()? != SNAPSHOT_VERSION {
        return Err(FormatError::UnsupportedVersion);
    }
    let net_text = cur.read_text()?;
    let network = WalletNetwork::parse_name(net_text).map_err(|_| FormatError::InvalidSnapshot)?;
    if network.as_str() != net_text {
        return Err(FormatError::InvalidSnapshot);
    }
    let desc_text = cur.read_text()?;
    let descriptor =
        WalletDescriptor::parse(desc_text, network).map_err(|_| FormatError::InvalidSnapshot)?;
    let canonical = WipingVec(descriptor.to_canonical_string().into_bytes());
    if canonical.0.as_slice() != desc_text.as_bytes() {
        return Err(FormatError::InvalidSnapshot);
    }
    Ok((network, descriptor))
}

fn check_same_wallet(existing: &[u8], incoming: &WalletState) -> Result<(), StorageError> {
    let (network, descriptor) = read_snapshot_identity(existing)?;
    if network != incoming.network() || descriptor != *incoming.derivation().descriptor() {
        return Err(StorageError::WalletMismatch);
    }
    Ok(())
}

/// Persists canonical [`WalletState`] snapshots inside an [`OpenedWallet`]'s sealed state file.
///
/// Once a folder holds a snapshot, [`WalletStore::save`] refuses any [`WalletState`] with a
/// different network or canonical descriptor before mutating memory or disk. [`WalletStore::load`]
/// returns `Ok(None)` only for an unlocked, unpoisoned folder that has never saved a snapshot.
pub struct WalletSnapshotStore<'a> {
    wallet: &'a mut OpenedWallet,
    now_unix: u64,
}

impl fmt::Debug for WalletSnapshotStore<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WalletSnapshotStore")
            .field("wallet", &self.wallet)
            .field("now_unix", &self.now_unix)
            .finish()
    }
}

impl<'a> WalletSnapshotStore<'a> {
    /// Wraps `wallet` as a [`WalletStore`] that observes `now_unix` on each save.
    pub fn new(wallet: &'a mut OpenedWallet, now_unix: u64) -> Self {
        Self { wallet, now_unix }
    }

    /// Updates the Unix timestamp observed on subsequent [`WalletStore::save`] calls.
    pub fn set_now_unix(&mut self, now_unix: u64) {
        self.now_unix = now_unix;
    }
}

impl WalletStore for WalletSnapshotStore<'_> {
    type Error = StorageError;

    fn load(&mut self) -> Result<Option<Vec<u8>>, Self::Error> {
        self.wallet.require_writable()?;
        Ok(self.wallet.snapshot().map(<[u8]>::to_vec))
    }

    fn save(&mut self, wallet: &WalletState) -> Result<(), Self::Error> {
        self.wallet.require_writable()?;
        if let Some(existing) = self.wallet.snapshot() {
            check_same_wallet(existing, wallet)?;
        }
        let encoded = WipingVec(wallet.to_snapshot_bytes());
        self.wallet.save_snapshot(&encoded.0, self.now_unix)
    }
}
