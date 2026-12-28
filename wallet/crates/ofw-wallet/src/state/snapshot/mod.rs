//! Versioned canonical bytes. Only authenticated storage can vouch for the checkpoint,
//! server observations and historical Merkle proof results.

mod decode;
mod encode;

use crate::WalletState;

/// Maximum size of the canonical bytes before sealing.
pub const MAX_SNAPSHOT_BYTES: usize = 16 * 1024 * 1024;
/// Version of the canonical binary layout.
pub const SNAPSHOT_VERSION: u32 = 1;

/// Atomic persistence of one canonical wallet snapshot.
pub trait WalletStore {
    /// Storage or authentication failure.
    type Error;

    /// Returns the authenticated bytes of the last save, or none for an empty store.
    fn load(&mut self) -> Result<Option<Vec<u8>>, Self::Error>;

    /// Atomically replaces the old snapshot with the wallet's canonical bytes.
    /// A failed save keeps the old snapshot or reports an uncertain commit. A reopen
    /// then returns the new snapshot, or the old one if a power loss came first.
    /// After an uncertain commit, the caller must reopen and reload before saving
    /// again, because its live state can be older than the stored one.
    fn save(&mut self, wallet: &WalletState) -> Result<(), Self::Error>;
}

const MAGIC: &[u8; 4] = b"OFWS";
const NO_INDEX: u32 = u32::MAX;
const PENDING: u8 = 0;
const CONFLICTED: u8 = 1;
const CORE: u8 = 2;
const SPV: u8 = 3;
// Only pending and conflicted records may carry this bit.
const DISPROVED: u8 = 1 << 2;
