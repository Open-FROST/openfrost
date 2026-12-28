//! Inputs from a trusted adapter and the result of one complete commit.

#[cfg(test)]
mod anchor_tests;
#[cfg(test)]
mod boundary_tests;
#[cfg(test)]
mod eviction_tests;
#[cfg(test)]
pub(crate) mod fixtures;
#[cfg(test)]
mod graph_tests;
#[cfg(test)]
mod invariants;
#[cfg(test)]
mod limit_tests;
#[cfg(test)]
mod position_tests;
#[cfg(test)]
mod proof_tests;
#[cfg(test)]
mod reorg_tests;
#[cfg(test)]
mod rescan_case;
#[cfg(test)]
mod rescan_repair_tests;
#[cfg(test)]
mod rescan_tests;
#[cfg(test)]
mod tests_fault;

use std::collections::BTreeSet;

use bitcoin::{BlockHash, Txid};

use crate::{HeaderChain, StoredTx};

/// Default raw byte budget for unprotected, untrusted pending transactions.
pub const DEFAULT_MAX_UNTRUSTED_BYTES: usize = 2 * 1024 * 1024;

/// One complete batch of changes from an adapter that has checked its backend responses.
///
/// The adapter must verify the tip, proofs, coverage of active anchors and mempool status.
/// An omitted record means unchanged, except above the common ancestor of a verified fork.
pub struct SyncUpdate {
    pub(crate) tip: (u64, BlockHash),
    pub(crate) headers: Option<HeaderChain>,
    pub(crate) max_reorg_depth: u64,
    /// Whether `headers` starts at an earlier checkpoint that the user chose.
    pub(crate) rescan: bool,
    /// Highest shared block of a verified Core fork.
    pub(crate) core_fork: Option<u64>,
    pub(crate) txs: Vec<StoredTx>,
    /// Locally broadcast transactions stay in the wallet even under storage pressure.
    pub broadcast_txids: BTreeSet<Txid>,
    /// Raw byte limit before the wallet also enforces the full snapshot cap.
    pub max_untrusted_bytes: usize,
}

impl SyncUpdate {
    /// Stages a trusted Core result after the adapter checked the checkpoint and active chain.
    ///
    /// The tip can only move up, and no stored confirmation can change. Use
    /// [`SyncUpdate::core_reorg`] for a fork.
    pub fn core(tip: (u64, BlockHash), txs: Vec<StoredTx>) -> Self {
        Self {
            tip,
            headers: None,
            max_reorg_depth: 0,
            rescan: false,
            core_fork: None,
            txs,
            broadcast_txids: BTreeSet::new(),
            max_untrusted_bytes: DEFAULT_MAX_UNTRUSTED_BYTES,
        }
    }

    /// Stages a verified fork of the user's own Core node. The tip can be lower than, level
    /// with or above the committed one.
    ///
    /// The wallet can't check proof of work here. Before this call the adapter must prove that:
    ///
    /// - `tip` is the tip of the node's active chain, and every confirmation in `txs` is in
    ///   that chain, all read at this one tip.
    /// - The block at `common_height` is in both the old and the active chain, and the block of
    ///   every retained header, stored confirmation and old tip above it is not active. The
    ///   highest wallet block that is still active meets this.
    /// - A tip at or below the committed height comes from the backend that set that height.
    /// - `txs` covers every wallet transaction that the node confirms above `common_height` or
    ///   still has in its mempool.
    ///
    /// The commit disconnects all confirmations above `common_height`. One that `txs` leaves out
    /// becomes a conflict and no longer has protection from the storage limits. Confirmations
    /// at or below `common_height` stay, as in [`SyncUpdate::core`]. The update fails if
    /// `common_height` is below the checkpoint or above either tip, or if the new branch
    /// contradicts a block that the wallet knows. An error changes nothing.
    pub fn core_reorg(tip: (u64, BlockHash), common_height: u64, txs: Vec<StoredTx>) -> Self {
        Self {
            core_fork: Some(common_height),
            ..Self::core(tip, txs)
        }
    }

    /// Stages a complete header chain and the verified history at its tip. Such a batch
    /// proves blocks, not its source, so a transaction with `source_trusted` fails the update.
    pub fn headers(chain: HeaderChain, max_reorg_depth: u64, txs: Vec<StoredTx>) -> Self {
        let tip = chain.tip();
        Self {
            max_reorg_depth,
            headers: Some(chain),
            ..Self::core(tip, txs)
        }
    }

    /// Stages a complete rescan from the checkpoint of `chain`, which must be earlier than the
    /// committed one. It finds payments below the committed checkpoint, which
    /// [`SyncUpdate::headers`] refuses.
    ///
    /// Nothing changes before the commit, so an interrupted rescan needs no cleanup. The commit
    /// checks the batch against `chain` and compacts the headers again. The checkpoint ends no
    /// lower than before. Labels, freeze flags, address cursors, the birthday and all stored
    /// transactions stay, and `txs` adds to them. The usual storage limits apply.
    ///
    /// A stored confirmation that contradicts `chain` is wrong, because the committed checkpoint
    /// allows only one history below it. The commit disconnects it, as after a fork. `txs` can
    /// prove the transaction in its real block or report another status. Without either it becomes
    /// a conflict and its value leaves the balance. A confirmation below the start of `chain`
    /// stays, unless it names a block that `chain` has at another height. If `txs` contradicts one
    /// that stays, the commit fails. Start again at or below its height.
    ///
    /// A rescan can't recover from a fork below the committed checkpoint. That needs a new wallet
    /// from a checkpoint below the fork, with the old labels.
    ///
    /// Before this call the adapter must make sure that:
    ///
    /// - The user asked for the rescan and trusts the earlier checkpoint with its prior times.
    /// - `chain` passed the clock check and reaches the committed tip. After a fork, run a plain
    ///   sync first.
    /// - Discovery ran again for every address from the earlier checkpoint, without the cached
    ///   histories of the session, and `txs` holds all its results.
    /// - [`SyncUpdate::broadcast_txids`] names the wallet's own broadcasts again. The wallet
    ///   doesn't store these marks, and the storage limits can evict an unconfirmed transaction
    ///   that has no other protection.
    ///
    /// # Errors
    ///
    /// Any error leaves the wallet unchanged. A rescan adds these to the errors of
    /// [`SyncUpdate::headers`].
    ///
    /// - [`crate::WalletError::InvalidCheckpoint`] if the checkpoint isn't earlier.
    /// - [`crate::WalletError::InsufficientChainWork`] if `chain` doesn't hold the committed tip.
    /// - [`crate::WalletError::BrokenHeaderChain`] if it doesn't hold the committed checkpoint.
    /// - [`crate::WalletError::InvalidTransaction`] if a confirmation in `txs` contradicts it.
    /// - [`crate::WalletError::ReorgBelowCheckpoint`] if `txs` contradicts a stored confirmation
    ///   below the start of `chain`.
    pub fn rescan(chain: HeaderChain, max_reorg_depth: u64, txs: Vec<StoredTx>) -> Self {
        Self {
            rescan: true,
            ..Self::headers(chain, max_reorg_depth, txs)
        }
    }
}

/// Information the caller should show after a successful commit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncWarning {
    /// Storage pressure removed unprotected pending transactions.
    EvictedUntrusted {
        /// Number of transactions removed across both byte limits.
        count: usize,
    },
    /// The node pruned blocks after the wallet's birthday, so the rescan could not read them.
    ///
    /// Only the Core adapter adds this warning. The wallet itself never creates it. The caller
    /// must tell the user that older payments can be missing from the history and the balance,
    /// that another sync with this node can't find them, and that a node with all blocks since
    /// the birthday can.
    ClampedFromBirthday {
        /// Height at which the scan had to start to be complete.
        birthday_height: u64,
    },
}

/// Result of a completed wallet update.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SyncReport {
    /// Warnings from this commit only.
    pub warnings: Vec<SyncWarning>,
}
