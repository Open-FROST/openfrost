use bitcoin::BlockHash;

use crate::VerifiedTx;

/// Evidence retained for a block confirmation, including after header compaction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnchorProvenance {
    /// Bitcoin Core reported this confirmation.
    CoreConfirmed,
    /// A Merkle inclusion proof placed the transaction in this block.
    SpvVerified {
        /// Zero-based position in the block.
        tx_index: u64,
    },
}

/// Block identity and the strongest evidence for a confirmation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TxAnchor {
    /// Height of the containing block.
    pub height: u64,
    /// Hash of the containing block.
    pub block_hash: BlockHash,
    /// How the wallet established this confirmation.
    pub provenance: AnchorProvenance,
}

impl TxAnchor {
    pub(super) fn position(self, coinbase: bool) -> Option<u64> {
        match self.provenance {
            AnchorProvenance::CoreConfirmed => coinbase.then_some(0),
            AnchorProvenance::SpvVerified { tx_index } => Some(tx_index),
        }
    }

    pub(super) fn precedes(self, child: Self) -> bool {
        if self.height != child.height {
            return self.height < child.height;
        }
        match (self.position(false), child.position(false)) {
            (Some(parent), Some(spend)) => parent < spend,
            _ => true,
        }
    }
}

/// Raw transaction, backend status and persistent evidence against a claim.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredTx {
    pub(crate) verified: VerifiedTx,
    pub(crate) anchor: Option<TxAnchor>,
    pub(crate) server_conflicted: bool,
    pub(crate) disproved: bool,
    pub(crate) active_mempool: bool,
    pub(crate) source_trusted: bool,
}

impl StoredTx {
    /// Records a pending transaction. Trust also requires active, trusted wallet inputs.
    /// Set `source_trusted` only for a report from the user's own Core node.
    pub fn pending(verified: VerifiedTx, active_mempool: bool, source_trusted: bool) -> Self {
        Self {
            verified,
            anchor: None,
            server_conflicted: false,
            disproved: false,
            active_mempool,
            source_trusted,
        }
    }

    /// Records a conflict or an orphan without giving it any spendable outputs.
    pub fn conflicted(verified: VerifiedTx) -> Self {
        Self {
            server_conflicted: true,
            ..Self::pending(verified, false, false)
        }
    }

    /// Records a confirmation checked against the caller's trusted Core node.
    pub fn core_confirmed(verified: VerifiedTx, height: u64, block_hash: BlockHash) -> Self {
        let provenance = AnchorProvenance::CoreConfirmed;
        Self {
            anchor: Some(TxAnchor {
                height,
                block_hash,
                provenance,
            }),
            ..Self::pending(verified, false, false)
        }
    }

    pub(super) fn disconnect(&mut self) {
        self.anchor = None;
        self.server_conflicted = true;
        self.active_mempool = false;
        self.source_trusted = false;
    }

    /// Returns the transaction with its original bytes.
    pub fn verified(&self) -> &VerifiedTx {
        &self.verified
    }

    /// Returns the confirmation if the transaction is anchored.
    pub fn anchor(&self) -> Option<TxAnchor> {
        self.anchor
    }

    /// Reports whether stored input evidence has disproved this claim.
    pub fn disproved(&self) -> bool {
        self.disproved
    }

    /// Reports a backend conflict, disconnection or lost non-canonical ancestor.
    /// A confirmed descendant overrides it.
    pub fn server_conflicted(&self) -> bool {
        self.server_conflicted
    }

    /// Reports whether the backend saw the transaction in its active mempool.
    pub fn active_mempool(&self) -> bool {
        self.active_mempool
    }

    /// Reports the backend's trust flag before the wallet checks the inputs.
    pub fn source_trusted(&self) -> bool {
        self.source_trusted
    }
}
