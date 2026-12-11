//! This module verifies Bitcoin Merkle SPV inclusion proofs against 80-byte block headers.

use sha2::{Digest, Sha256};

use crate::{ElectrumError, Txid};

/// A Bitcoin block header holds the 32-byte Merkle root at byte range 36..68.
const HEADER_MERKLE_START: usize = 36;
const HEADER_MERKLE_END: usize = 68;

/// A Merkle branch has at most 64 levels so the 64-bit transaction index stays bounded.
pub const MAX_MERKLE_DEPTH: usize = 64;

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
/// The verifier checks `merkle.len() <= 64` and ensures `pos` uses no bits past the branch depth.
/// This function blocks CVE-2012-2459 duplicate-subtree malleability while allowing odd-length
/// Bitcoin block levels. It rejects right-side duplicates, top-level duplicates and any distinct
/// right sibling above a duplicated rightmost node.
///
/// # Errors
///
/// Any branch depth overflow, out-of-range position, duplicate-hash violation or root mismatch
/// gives [`ElectrumError::InvalidMerkleProof`].
pub fn verify_merkle_root(
    txid: &Txid,
    proof: &MerkleProof,
    header_80: &[u8; 80],
) -> Result<(), ElectrumError> {
    let depth = proof.merkle.len();
    if depth > MAX_MERKLE_DEPTH || (depth < 64 && (proof.pos >> depth) != 0) {
        return Err(ElectrumError::InvalidMerkleProof);
    }
    let root = compute_root(*txid.as_bytes(), &proof.merkle, proof.pos)?;
    if root != header_80[HEADER_MERKLE_START..HEADER_MERKLE_END] {
        return Err(ElectrumError::InvalidMerkleProof);
    }
    Ok(())
}

/// Walks the Merkle branch from leaf to root while enforcing duplicate-subtree invariants.
fn compute_root(
    leaf: [u8; 32],
    branch: &[[u8; 32]],
    mut pos: u64,
) -> Result<[u8; 32], ElectrumError> {
    let mut cur = leaf;
    let mut on_right_edge = false;
    let last_level = branch.len().saturating_sub(1);
    for (level, sibling) in branch.iter().enumerate() {
        let is_right = (pos & 1) == 1;
        check_duplicate(
            cur == *sibling,
            is_right,
            level == last_level,
            &mut on_right_edge,
        )?;
        cur = if is_right {
            sha256d_pair(sibling, &cur)
        } else {
            sha256d_pair(&cur, sibling)
        };
        pos >>= 1;
    }
    if pos != 0 {
        return Err(ElectrumError::InvalidMerkleProof);
    }
    Ok(cur)
}

/// Rejects CVE-2012-2459 duplicate nodes while accepting valid rightmost odd-level padding.
fn check_duplicate(
    same_hash: bool,
    is_right: bool,
    is_last_level: bool,
    on_right_edge: &mut bool,
) -> Result<(), ElectrumError> {
    if same_hash {
        if is_right || is_last_level {
            return Err(ElectrumError::InvalidMerkleProof);
        }
        *on_right_edge = true;
        return Ok(());
    }
    if *on_right_edge && !is_right {
        return Err(ElectrumError::InvalidMerkleProof);
    }
    Ok(())
}

/// Computes `SHA256(SHA256(left || right))` for two 32-byte internal Bitcoin hashes.
fn sha256d_pair(left: &[u8; 32], right: &[u8; 32]) -> [u8; 32] {
    let mut first = Sha256::new();
    first.update(left);
    first.update(right);
    let inner = first.finalize();
    Sha256::digest(inner).into()
}
