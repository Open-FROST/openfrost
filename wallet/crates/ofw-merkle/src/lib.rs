//! This crate computes the Merkle root that a Bitcoin inclusion proof leads to.
//!
//! The Electrum client and the wallet engine share this one copy. All hashes use the internal byte
//! order of block headers and serialized outpoints.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

use sha2::{Digest, Sha256};

/// A Merkle branch has at most 64 levels so the 64-bit transaction index stays bounded.
pub const MAX_MERKLE_DEPTH: usize = 64;

/// No valid output holds more than 21 million bitcoin, in satoshis.
const MAX_MONEY: u64 = 2_100_000_000_000_000;

/// `merkle_root` walks `branch` from `leaf` at the zero-based index `pos` up to the root.
///
/// The walk returns `None` for a branch over [`MAX_MERKLE_DEPTH`] or an index with bits past the
/// branch depth. It blocks CVE-2012-2459 duplicate-subtree malleability while allowing odd-length
/// Bitcoin block levels. It rejects right-side duplicates, top-level duplicates and any distinct
/// right sibling above a duplicated rightmost node.
///
/// It also refuses a tree node that has the shape of a 64-byte transaction. A miner could put such
/// a transaction in a block and use its two halves as a level that the block doesn't have.
///
/// The result proves nothing by itself. The caller must compare it with the root in a header it
/// has verified, and must refuse a leaf that is a 64-byte transaction (CVE-2017-12842).
pub fn merkle_root(leaf: [u8; 32], branch: &[[u8; 32]], mut pos: u64) -> Option<[u8; 32]> {
    let depth = branch.len();
    if depth > MAX_MERKLE_DEPTH || (depth < MAX_MERKLE_DEPTH && (pos >> depth) != 0) {
        return None;
    }
    let mut cur = leaf;
    let mut on_right_edge = false;
    for (level, sibling) in branch.iter().enumerate() {
        let is_right = (pos & 1) == 1;
        if cur == *sibling {
            if is_right || level + 1 == depth {
                return None;
            }
            on_right_edge = true;
        } else if on_right_edge && !is_right {
            return None;
        }
        let (left, right) = if is_right {
            (sibling, &cur)
        } else {
            (&cur, sibling)
        };
        if is_transaction(left, right) {
            return None;
        }
        cur = sha256d_pair(left, right);
        pos >>= 1;
    }
    Some(cur)
}

/// `is_transaction` says whether a node's 64 bytes can also be a valid transaction.
///
/// Only one shape fits: one input and one output whose two scripts take four bytes together. An
/// honest node has it by chance less than once in a trillion.
fn is_transaction(left: &[u8; 32], right: &[u8; 32]) -> bool {
    const INPUT_COUNT: usize = 4;
    const SCRIPT_LEN: usize = INPUT_COUNT + 1 + 36;
    const SCRIPT_BYTES: usize = 4;
    let byte = |at: usize| if at < 32 { left[at] } else { right[at - 32] };
    let script = usize::from(byte(SCRIPT_LEN));
    if byte(INPUT_COUNT) != 1 || script > SCRIPT_BYTES {
        return false;
    }
    let output_count = SCRIPT_LEN + 1 + script + 4;
    let value = output_count + 1;
    let sats = u64::from_le_bytes(std::array::from_fn(|i| byte(value + i)));
    byte(output_count) == 1
        && usize::from(byte(value + 8)) == SCRIPT_BYTES - script
        && sats <= MAX_MONEY
}

/// Computes `SHA256(SHA256(left || right))` for two 32-byte internal Bitcoin hashes.
fn sha256d_pair(left: &[u8; 32], right: &[u8; 32]) -> [u8; 32] {
    let mut first = Sha256::new();
    first.update(left);
    first.update(right);
    let inner = first.finalize();
    Sha256::digest(inner).into()
}
