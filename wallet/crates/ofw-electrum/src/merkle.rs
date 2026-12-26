//! This module checks the Merkle proofs of an Electrum server against 80-byte block headers.

use ofw_merkle::merkle_root;

use crate::{ElectrumError, Txid};

pub use ofw_merkle::MAX_MERKLE_DEPTH;

/// A Bitcoin block header holds the 32-byte Merkle root at byte range 36..68.
const HEADER_MERKLE_START: usize = 36;
const HEADER_MERKLE_END: usize = 68;

/// `MerkleProof` holds the sibling branch returned by `blockchain.transaction.get_merkle`.
///
/// Every sibling digest in `merkle` uses internal Bitcoin SHA-256d byte order, matching
/// [`Txid::as_bytes`] and bytes `36..68` of the 80-byte block header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MerkleProof {
    /// This is the block height reported for the transaction.
    pub block_height: u64,
    /// These are the 32-byte sibling hashes in internal byte order, from leaf to root.
    pub merkle: Vec<[u8; 32]>,
    /// This is the zero-based transaction index inside the block.
    pub pos: u64,
}

/// `verify_merkle_root` checks that `proof` links `txid` to the Merkle root in `header_80`.
///
/// Callers must validate `header_80` for Proof of Work and chain linkage from a trusted checkpoint
/// or genesis block before trusting this proof. A hostile server can otherwise forge a
/// self-consistent header and branch pair.
///
/// [`merkle_root`] checks the branch depth and the position. It refuses duplicate subtrees and any
/// tree node that has the shape of a 64-byte transaction.
///
/// # Errors
///
/// Any branch depth overflow, out-of-range position, duplicate-hash violation, node with the shape
/// of a 64-byte transaction or root mismatch gives [`ElectrumError::InvalidMerkleProof`].
pub fn verify_merkle_root(
    txid: &Txid,
    proof: &MerkleProof,
    header_80: &[u8; 80],
) -> Result<(), ElectrumError> {
    match merkle_root(*txid.as_bytes(), &proof.merkle, proof.pos) {
        Some(root) if root == header_80[HEADER_MERKLE_START..HEADER_MERKLE_END] => Ok(()),
        _ => Err(ElectrumError::InvalidMerkleProof),
    }
}
