//! Validate the complete input graph before discarding unrelated backend records.

use std::collections::{BTreeMap, BTreeSet};

use bitcoin::{BlockHash, OutPoint, Script, TxOut};

use super::canonical::{heights, Heights};
use super::relations::{inputs, Relations};
use crate::{StoredTx, TxAnchor, WalletError, WalletState, COINBASE_MATURITY, MAX_MONEY};

#[derive(Default)]
struct Blocks {
    by_height: BTreeMap<u64, BlockHash>,
    by_hash: BTreeMap<BlockHash, u64>,
}

impl Blocks {
    fn from_chain(wallet: &WalletState) -> Result<Self, WalletError> {
        let mut blocks = Self::default();
        let headers = &wallet.headers;
        let (height, hash) = wallet.tip;
        if height == u64::MAX || height < headers.tip().0 {
            return Err(WalletError::InvalidSnapshot);
        }
        blocks.record(height, hash);
        for h in headers.checkpoint().height()..=headers.tip().0 {
            let hash = headers.hash_at(h).ok_or(WalletError::InvalidSnapshot)?;
            if !blocks.record(h, hash) {
                return Err(WalletError::InvalidSnapshot);
            }
        }
        Ok(blocks)
    }

    // Multiple transactions may name a block. Neither side of its identity can change.
    fn record(&mut self, height: u64, hash: BlockHash) -> bool {
        *self.by_height.entry(height).or_insert(hash) == hash
            && *self.by_hash.entry(hash).or_insert(height) == height
    }
}

impl WalletState {
    pub(super) fn check_batch(&mut self, previous: &Self) -> Result<(), WalletError> {
        let edges = Relations::new(&self.txs)?;
        let confirmed = heights(&self.txs, &edges)?;
        self.check_orphans(previous, &confirmed, &edges)?;
        self.invalidate_stale_spends(previous, &confirmed);
        self.validate_index(&confirmed, &edges)?;
        self.expand_scripts()?;
        self.filter_incoming(previous, edges);
        Ok(())
    }

    pub(super) fn validate_index(
        &self,
        confirmed: &Heights,
        edges: &Relations,
    ) -> Result<(), WalletError> {
        let mut blocks = Blocks::from_chain(self)?;
        let mut positions = BTreeSet::new();
        let mut spent = BTreeSet::new();
        for (id, record) in &self.txs {
            let known = confirmed.contains_key(id);
            self.validate_status(record, known, &mut blocks, &mut positions)?;
            if known
                && (record.disproved
                    || record.server_conflicted
                    || inputs(record).any(|op| !spent.insert(op)))
            {
                return Err(WalletError::InvalidTransaction);
            }
            if !record.server_conflicted && !record.disproved && !record.verified.is_coinbase() {
                self.validate_inputs(record, confirmed)?;
            }
        }
        self.validate_positions(confirmed, edges)
    }

    fn validate_status(
        &self,
        record: &StoredTx,
        confirmed: bool,
        blocks: &mut Blocks,
        positions: &mut BTreeSet<(u64, u64)>,
    ) -> Result<(), WalletError> {
        let coinbase = record.verified.is_coinbase();
        let Some(anchor) = record.anchor else {
            if (coinbase && !confirmed && !record.server_conflicted)
                || (record.server_conflicted && (record.source_trusted || record.active_mempool))
            {
                return Err(WalletError::InvalidTransaction);
            }
            return Ok(());
        };
        if record.server_conflicted
            || record.disproved
            || record.active_mempool
            || record.source_trusted
        {
            return Err(WalletError::InvalidTransaction);
        }
        self.validate_anchor(anchor, coinbase, blocks, positions)
    }

    fn validate_anchor(
        &self,
        anchor: TxAnchor,
        coinbase: bool,
        blocks: &mut Blocks,
        positions: &mut BTreeSet<(u64, u64)>,
    ) -> Result<(), WalletError> {
        let h = anchor.height;
        if (h == 0 && !coinbase) || h > self.tip.0 || !blocks.record(h, anchor.block_hash) {
            return Err(WalletError::InvalidTransaction);
        }
        if let Some(tx_index) = anchor.position(coinbase) {
            if (tx_index == 0) != coinbase || !positions.insert((h, tx_index)) {
                return Err(WalletError::InvalidTransaction);
            }
        }
        Ok(())
    }

    pub(super) fn output(&self, op: OutPoint) -> Option<&TxOut> {
        self.txs
            .get(&op.txid)?
            .verified
            .transaction()
            .output
            .get(op.vout as usize)
    }

    fn validate_inputs(&self, record: &StoredTx, confirmed: &Heights) -> Result<(), WalletError> {
        let mut known = true;
        let mut sum = 0u64;
        let tx = record.verified.transaction();
        for input in &tx.input {
            let op = input.previous_output;
            let Some(parent) = self.txs.get(&op.txid) else {
                known = false;
                continue;
            };
            self.check_parent(record, parent, confirmed)?;
            let out = self.output(op).ok_or(WalletError::InvalidTransaction)?;
            sum = sum
                .checked_add(out.value.to_sat())
                .filter(|&s| s <= MAX_MONEY)
                .ok_or(WalletError::InvalidTransaction)?;
        }
        if known && tx.output.iter().map(|o| o.value.to_sat()).sum::<u64>() > sum {
            return Err(WalletError::InvalidTransaction);
        }
        Ok(())
    }

    fn check_orphans(
        &mut self,
        previous: &Self,
        confirmed: &Heights,
        edges: &Relations,
    ) -> Result<(), WalletError> {
        for &id in &edges.parents_first {
            let record = &self.txs[&id];
            if !record.verified.is_coinbase() || confirmed.contains_key(&id) {
                continue;
            }
            // A fork can disconnect the only child implying this reward.
            if previous
                .txs
                .get(&id)
                .is_some_and(|old| !old.server_conflicted)
            {
                self.txs.get_mut(&id).expect("stored coinbase").disconnect();
            }
            for child in edges.children.get(&id).into_iter().flatten() {
                if !previous.txs.contains_key(child) && !self.txs[child].server_conflicted {
                    return Err(WalletError::InvalidTransaction);
                }
            }
        }
        Ok(())
    }

    /// A newly discovered parent may disprove an older receipt. Keep the invalid record
    /// as conflict evidence. Fresh live claims still have to pass the full index check.
    fn invalidate_stale_spends(&mut self, previous: &Self, confirmed: &Heights) {
        let mut stale = Vec::new();
        for (&id, child) in &self.txs {
            if confirmed.contains_key(&id)
                || child.disproved
                || child.verified.is_coinbase()
                || (!child.server_conflicted && !previous.txs.contains_key(&id))
            {
                continue;
            }
            if self.validate_inputs(child, confirmed).is_err() {
                stale.push(id);
            }
        }
        for id in stale {
            self.txs.get_mut(&id).expect("stored spend").disproved = true;
        }
    }

    fn check_parent(
        &self,
        child: &StoredTx,
        parent: &StoredTx,
        confirmed: &Heights,
    ) -> Result<(), WalletError> {
        if let (Some(before), Some(after)) = (parent.anchor, child.anchor) {
            if !before.precedes(after) {
                return Err(WalletError::InvalidTransaction);
            }
        }
        if parent.verified.is_coinbase() {
            let Some(height) = confirmed.get(&parent.verified.txid()) else {
                // Orphans propagate a conflict. Only a known height can prove immaturity.
                return Ok(());
            };
            let spend = confirmed
                .get(&child.verified.txid())
                .copied()
                .unwrap_or(self.tip.0 + 1);
            if spend.saturating_sub(*height) < COINBASE_MATURITY {
                return Err(WalletError::InvalidTransaction);
            }
        }
        Ok(())
    }

    /// Probe each newly derived script once, even if transactions arrived in reverse order.
    pub(super) fn expand_scripts(&mut self) -> Result<(), WalletError> {
        let outputs: BTreeSet<&Script> = self
            .txs
            .values()
            .flat_map(|t| &t.verified.transaction().output)
            .map(|out| out.script_pubkey.as_script())
            .collect();
        let mut todo: Vec<_> = outputs
            .iter()
            .filter_map(|s| self.derivation.locate_script(s))
            .collect();
        while let Some((chain, index)) = todo.pop() {
            for loc in self.derivation.mark_used(chain, index)? {
                let script = &self.derivation.all_derived_scripts()[&loc];
                if outputs.contains(script.as_script()) {
                    todo.push(loc);
                }
            }
        }
        Ok(())
    }

    pub(super) fn owns(&self, op: OutPoint) -> bool {
        self.output(op)
            .is_some_and(|out| self.derivation.locate_script(&out.script_pubkey).is_some())
    }
}
