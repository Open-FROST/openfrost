//! Persistent [`ofw_wallet::WalletStore`] adapter backed by an [`OpenedWallet`].

#![forbid(unsafe_code)]

use std::fmt;

use ofw_wallet::{WalletState, WalletStore, SNAPSHOT_VERSION};

use crate::record::MAX_SNAPSHOT_BYTES;
use crate::wallet_session::OpenedWallet;
use crate::{FormatError, StorageError};

const SNAPSHOT_MAGIC: &[u8; 4] = b"OFWS";
const SNAPSHOT_HEADER_VERSION_V1: u32 = 1;
const _: () = assert!(
    SNAPSHOT_VERSION == SNAPSHOT_HEADER_VERSION_V1,
    "a new SNAPSHOT_VERSION needs a header reader for old wallet folders"
);
const U32_FIELD_BYTES: usize = 4;
const MIN_SNAPSHOT_HEADER_BYTES: usize = SNAPSHOT_MAGIC.len() + U32_FIELD_BYTES;

/// Owns a temporary plaintext byte vector and wipes it on drop, including during unwinds.
struct WipingVec(Vec<u8>);

#[cfg(test)]
std::thread_local! {
    static WIPED_VECS: std::cell::RefCell<Vec<(ofw_secret::Secret, usize, bool)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

#[cfg(test)]
pub(crate) fn take_wiped_vecs() -> Vec<(ofw_secret::Secret, usize, bool)> {
    WIPED_VECS.with(|record| record.take())
}

impl Drop for WipingVec {
    fn drop(&mut self) {
        #[cfg(test)]
        let before = ofw_secret::Secret::from_bytes(&self.0);
        ofw_secret::wipe(&mut self.0);
        #[cfg(test)]
        WIPED_VECS.with(|record| {
            let zeroed = self.0.iter().all(|&byte| byte == 0);
            record.borrow_mut().push((before, self.0.len(), zeroed));
        });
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

    fn read_field(&mut self) -> Result<&'a [u8], FormatError> {
        let len = usize::try_from(self.read_u32()?).map_err(|_| FormatError::Truncated)?;
        self.take(len)
    }
}

/// Walks the `OFWS` v1 magic, version and `(network, descriptor)` byte fields without copying.
fn read_snapshot_header(bytes: &[u8]) -> Result<(&[u8], &[u8]), FormatError> {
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
    if cur.read_u32()? != SNAPSHOT_HEADER_VERSION_V1 {
        return Err(FormatError::UnsupportedVersion);
    }
    let network = cur.read_field()?;
    let descriptor = cur.read_field()?;
    Ok((network, descriptor))
}

fn check_same_wallet(existing: &[u8], incoming: &[u8]) -> Result<(), StorageError> {
    let existing_id = read_snapshot_header(existing)?;
    let incoming_id = read_snapshot_header(incoming)?;
    if existing_id != incoming_id {
        return Err(StorageError::WalletMismatch);
    }
    Ok(())
}

/// Persists canonical [`WalletState`] snapshots inside an [`OpenedWallet`]'s sealed state file.
///
/// Once a folder holds a snapshot, [`WalletStore::save`] encodes the incoming wallet once into a
/// wiped buffer and compares its canonical `(network, descriptor)` bytes against the stored header
/// before mutating memory or disk. [`WalletStore::load`] returns `Ok(None)` only for an unlocked,
/// unpoisoned folder that has never saved a snapshot.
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
        let encoded = WipingVec(wallet.to_snapshot_bytes());
        if encoded.0.len() > MAX_SNAPSHOT_BYTES {
            return Err(FormatError::LimitExceeded.into());
        }
        if let Some(existing) = self.wallet.snapshot() {
            check_same_wallet(existing, &encoded.0)?;
        }
        self.wallet.save_snapshot(&encoded.0, self.now_unix)
    }
}
