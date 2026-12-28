//! Confirmations that this crate proves itself from a Merkle branch and a verified header chain.

use bitcoin::block::Header;
use bitcoin::consensus::deserialize;
use bitcoin::hashes::Hash;
use bitcoin::TxMerkleNode;
use ofw_merkle::merkle_root;

use super::{AnchorProvenance, StoredTx, TxAnchor};
use crate::{HeaderChain, VerifiedTx, WalletError};

/// An untrusted claim that a block holds a transaction. [`StoredTx::spv_confirmed`] checks it.
///
/// All hashes use the internal byte order of a block header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpvProof {
    /// Height of the block.
    pub height: u64,
    /// Zero-based position of the transaction in the block.
    pub tx_index: u64,
    /// Sibling hashes from the transaction up to the root.
    pub branch: Vec<[u8; 32]>,
    /// Raw header of the block. [`HeaderChain::header_bytes_at`] has it above the checkpoint.
    /// The chain keeps only the hash of a later checkpoint than genesis, so the adapter must
    /// fetch the header of that block.
    pub header: [u8; 80],
}

impl StoredTx {
    /// Records a confirmation that `proof` establishes in a block of `chain`.
    ///
    /// This is the only way to a fresh [`AnchorProvenance::SpvVerified`] record. It checks that:
    ///
    /// - `chain` holds the block of `proof.header` at `proof.height`. A block below the
    ///   checkpoint or above the tip is not in the chain. The genesis block pays no wallet.
    /// - The branch leads from the txid at `proof.tx_index` to the root in that header, without
    ///   the duplicate subtrees of CVE-2012-2459. A [`VerifiedTx`] is never a 64-byte
    ///   transaction, so an inner tree node can't pass for one (CVE-2017-12842). No node of the
    ///   branch has the shape of such a transaction either.
    ///
    /// The commit then checks the block again. Only [`crate::SyncUpdate::headers`] and
    /// [`crate::SyncUpdate::rescan`] accept a fresh record, and only if their own chain has the
    /// same block at that height. The commit also reserves position zero for the coinbase.
    ///
    /// The adapter must start `chain` at a checkpoint the user trusts and check the headers
    /// against the clock. A proof covers the txid but not the witness. It also can't show that
    /// the server left no other transaction out.
    ///
    /// # Errors
    ///
    /// Any mismatch returns [`WalletError::InvalidMerkleProof`].
    pub fn spv_confirmed(
        verified: VerifiedTx,
        proof: &SpvProof,
        chain: &HeaderChain,
    ) -> Result<Self, WalletError> {
        const INVALID: WalletError = WalletError::InvalidMerkleProof;
        let header: Header = deserialize(&proof.header).map_err(|_| INVALID)?;
        let block_hash = header.block_hash();
        if proof.height == 0 || chain.hash_at(proof.height) != Some(block_hash) {
            return Err(INVALID);
        }
        let leaf = verified.txid().to_byte_array();
        let root = merkle_root(leaf, &proof.branch, proof.tx_index).ok_or(INVALID)?;
        if TxMerkleNode::from_byte_array(root) != header.merkle_root {
            return Err(INVALID);
        }
        let provenance = AnchorProvenance::SpvVerified {
            tx_index: proof.tx_index,
        };
        Ok(Self {
            anchor: Some(TxAnchor {
                height: proof.height,
                block_hash,
                provenance,
            }),
            ..Self::pending(verified, false, false)
        })
    }
}
