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
    pub(crate) txs: Vec<StoredTx>,
    /// Locally broadcast transactions stay in the wallet even under storage pressure.
    pub broadcast_txids: BTreeSet<Txid>,
    /// Raw byte limit before the wallet also enforces the full snapshot cap.
    pub max_untrusted_bytes: usize,
}

impl SyncUpdate {
    /// Stages a trusted Core result after the adapter checked the checkpoint and active chain.
    pub fn core(tip: (u64, BlockHash), txs: Vec<StoredTx>) -> Self {
        Self {
            tip,
            headers: None,
            max_reorg_depth: 0,
            txs,
            broadcast_txids: BTreeSet::new(),
            max_untrusted_bytes: DEFAULT_MAX_UNTRUSTED_BYTES,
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
}

/// Information the caller should show after a successful commit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncWarning {
    /// Storage pressure removed unprotected pending transactions.
    EvictedUntrusted {
        /// Number of transactions removed across both byte limits.
        count: usize,
    },
}

/// Result of a completed wallet update.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SyncReport {
    /// Warnings from this commit only.
    pub warnings: Vec<SyncWarning>,
}
