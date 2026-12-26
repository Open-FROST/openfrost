//! Durable wallet data and views rebuilt from the transaction index.

mod apply;
#[cfg(test)]
mod bound_tests;
mod canonical;
#[cfg(test)]
mod canonical_tests;
mod eviction;
#[cfg(test)]
mod eviction_evidence_tests;
#[cfg(test)]
mod evidence_tests;
mod fork;
#[cfg(test)]
mod fork_replay_tests;
mod history;
mod index;
mod positions;
#[cfg(test)]
mod pressure_tests;
#[cfg(test)]
mod property_tests;
mod relations;
#[cfg(test)]
mod replay_tests;
mod rescan;
#[cfg(test)]
mod reward_tests;
mod snapshot;
mod spv;
#[cfg(test)]
mod tests;
mod tx;
mod value;
#[cfg(test)]
mod walk_tests;

use std::collections::BTreeMap;
use std::fmt;

use bitcoin::{BlockHash, OutPoint, Txid};

use crate::{Checkpoint, DerivationState, HeaderChain, LabelStore, WalletError, WalletNetwork};

pub use canonical::NonCanonicalReason;
pub use snapshot::{WalletStore, MAX_SNAPSHOT_BYTES, SNAPSHOT_VERSION};
pub use spv::SpvProof;
pub use tx::{AnchorProvenance, StoredTx, TxAnchor};

/// Satoshi totals over the active unspent outputs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Balance {
    /// Mature confirmed value, including frozen coins.
    pub confirmed_sats: u64,
    /// Value of coinbases that cannot yet be spent.
    pub immature_sats: u64,
    /// Pending value backed entirely by trusted wallet inputs.
    pub trusted_pending_sats: u64,
    /// Other pending value.
    pub untrusted_pending_sats: u64,
    /// Frozen value across all categories.
    pub frozen_sats: u64,
    /// Mature, trusted and unfrozen value.
    pub spendable_sats: u64,
}

/// A live wallet output, keyed by its outpoint.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WalletUtxo {
    /// Value in satoshis.
    pub value_sats: u64,
    /// Depth of the funding transaction at the committed tip.
    pub confirmations: u64,
    /// Whether the funding transaction is a coinbase.
    pub is_coinbase: bool,
    /// Whether the output has a BIP-329 freeze flag.
    pub frozen: bool,
    /// Whether the funding transaction is confirmed or locally trusted.
    pub trusted: bool,
}

/// Wallet amounts and effective status of one transaction.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TxSummary {
    /// Total value sent to this wallet.
    pub received_sats: u64,
    /// Total value spent from known wallet outputs.
    pub spent_sats: u64,
    /// Minimum confirmations at the committed tip, including implied confirmations.
    pub confirmations: u64,
    /// The reason this record is history only. Canonical transactions have no reason.
    pub reason: Option<NonCanonicalReason>,
    /// Whether the record is outside the canonical set.
    pub conflicted: bool,
    /// Whether this transaction is confirmed or locally trusted.
    pub trusted: bool,
}

#[derive(Clone, Default)]
struct Views {
    utxos: BTreeMap<OutPoint, WalletUtxo>,
    summaries: BTreeMap<Txid, TxSummary>,
    balance: Balance,
}

/// Watch-only state at the last complete commit. All access to its parts is read-only.
#[derive(Clone)]
pub struct WalletState {
    derivation: DerivationState,
    birthday_height: u64,
    headers: HeaderChain,
    tip: (u64, BlockHash),
    txs: BTreeMap<Txid, StoredTx>,
    labels: LabelStore,
    views: Views,
}

impl fmt::Debug for WalletState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WalletState")
            .field("network", &self.network())
            .field("tip_height", &self.tip.0)
            .field("transactions", &self.txs.len())
            .finish()
    }
}

impl WalletState {
    /// Starts a wallet at a trusted checkpoint with the given derivation cursors.
    pub fn new(
        derivation: DerivationState,
        birthday_height: u64,
        checkpoint: Checkpoint,
    ) -> Result<Self, WalletError> {
        let network = derivation.descriptor().network();
        if checkpoint.network() != network {
            return Err(WalletError::WrongNetwork);
        }
        let headers = HeaderChain::new(checkpoint);
        Ok(Self {
            tip: headers.tip(),
            derivation,
            birthday_height,
            headers,
            txs: BTreeMap::new(),
            labels: LabelStore::new(network),
            views: Views::default(),
        })
    }

    /// Returns the network fixed by the descriptor.
    pub fn network(&self) -> WalletNetwork {
        self.derivation.descriptor().network()
    }

    /// Returns the configured start of discovery.
    pub fn birthday_height(&self) -> u64 {
        self.birthday_height
    }

    /// Borrows the descriptor, lookahead and cursors.
    pub fn derivation(&self) -> &DerivationState {
        &self.derivation
    }

    /// Returns the committed tip. It can be ahead of the last retained header.
    pub fn tip(&self) -> (u64, BlockHash) {
        self.tip
    }

    /// Borrows the checkpoint and retained proof-of-work headers.
    pub fn header_chain(&self) -> &HeaderChain {
        &self.headers
    }

    /// Borrows the verified transaction index, including foreign evidence, in txid order.
    pub fn txs(&self) -> &BTreeMap<Txid, StoredTx> {
        &self.txs
    }

    /// Borrows the active wallet outputs in outpoint order.
    pub fn utxos(&self) -> &BTreeMap<OutPoint, WalletUtxo> {
        &self.views.utxos
    }

    /// Borrows wallet summaries, including conflicts. Foreign evidence has no wallet row.
    pub fn transactions(&self) -> &BTreeMap<Txid, TxSummary> {
        &self.views.summaries
    }

    /// Returns the current satoshi totals.
    pub fn balance(&self) -> Balance {
        self.views.balance
    }

    /// Borrows the wallet's labels and freeze flags.
    pub fn labels(&self) -> &LabelStore {
        &self.labels
    }
}
