//! Validate the complete input graph before discarding unrelated backend records.

use std::collections::{BTreeMap, BTreeSet};

use bitcoin::{BlockHash, OutPoint, Script, TxOut, Txid};

use crate::{StoredTx, TxAnchor, WalletError, WalletState, COINBASE_MATURITY, MAX_MONEY};

impl WalletState {
    pub(super) fn validate_index(&self) -> Result<(), WalletError> {
        let (height, hash) = self.tip;
        if height == u64::MAX
            || height < self.headers.tip().0
            || self.headers.hash_at(height).is_some_and(|h| h != hash)
        {
            return Err(WalletError::InvalidSnapshot);
        }
        let mut blocks = BTreeMap::from([(height, hash)]);
        let mut positions = BTreeSet::new();
        for record in self.txs.values() {
            self.validate_status(record, &mut blocks, &mut positions)?;
            if !record.verified.is_coinbase() {
                self.validate_inputs(record)?;
            }
        }
        Ok(())
    }

    fn validate_status(
        &self,
        record: &StoredTx,
        blocks: &mut BTreeMap<u64, BlockHash>,
        positions: &mut BTreeSet<(u64, u64)>,
    ) -> Result<(), WalletError> {
        let coinbase = record.verified.is_coinbase();
        let Some(anchor) = record.anchor else {
            if (coinbase && !record.server_conflicted)
                || (record.server_conflicted && (record.source_trusted || record.active_mempool))
            {
                return Err(WalletError::InvalidTransaction);
            }
            return Ok(());
        };
        if record.server_conflicted || record.active_mempool || record.source_trusted {
            return Err(WalletError::InvalidTransaction);
        }
        self.validate_anchor(anchor, coinbase, blocks, positions)
    }

    fn validate_anchor(
        &self,
        anchor: TxAnchor,
        coinbase: bool,
        blocks: &mut BTreeMap<u64, BlockHash>,
        positions: &mut BTreeSet<(u64, u64)>,
    ) -> Result<(), WalletError> {
        let h = anchor.height;
        if (h == 0 && !coinbase)
            || h > self.tip.0
            || self
                .headers
                .hash_at(h)
                .is_some_and(|b| b != anchor.block_hash)
            || blocks
                .insert(h, anchor.block_hash)
                .is_some_and(|b| b != anchor.block_hash)
        {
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

    fn validate_inputs(&self, record: &StoredTx) -> Result<(), WalletError> {
        let mut known = true;
        let mut sum = 0u64;
        let tx = record.verified.transaction();
        for input in &tx.input {
            let op = input.previous_output;
            let Some(parent) = self.txs.get(&op.txid) else {
                known = false;
                continue;
            };
            self.check_parent(record, parent)?;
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

    /// A previously valid pending spend can lose coinbase maturity on a fork. Invalidate it
    /// only after merging all replacements. Fresh backend claims still have to pass validation.
    pub(super) fn invalidate_stale_spends(&mut self, incoming: &BTreeSet<Txid>) {
        let mut stale = Vec::new();
        for (&id, child) in &self.txs {
            if child.anchor.is_some() || incoming.contains(&id) {
                continue;
            }
            let invalid = child.verified.transaction().input.iter().any(|input| {
                self.txs
                    .get(&input.previous_output.txid)
                    .is_some_and(|parent| self.check_parent(child, parent).is_err())
            });
            if invalid {
                stale.push(id);
            }
        }
        for id in stale {
            self.txs.get_mut(&id).expect("stored spend").disconnect();
        }
    }

    fn check_parent(&self, child: &StoredTx, parent: &StoredTx) -> Result<(), WalletError> {
        if child.server_conflicted {
            return Ok(());
        }
        let Some(anchor) = parent.anchor else {
            if child.anchor.is_some() || parent.verified.is_coinbase() {
                return Err(WalletError::InvalidTransaction);
            }
            return Ok(());
        };
        let spend_height = child.anchor.map_or(self.tip.0 + 1, |a| a.height);
        if spend_height < anchor.height
            || child.anchor.is_some_and(|a| !anchor.precedes(a))
            || (parent.verified.is_coinbase() && spend_height - anchor.height < COINBASE_MATURITY)
        {
            return Err(WalletError::InvalidTransaction);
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

    pub(super) fn filter_relevant(&mut self) {
        let mut keep = BTreeSet::new();
        for (&id, entry) in &self.txs {
            let tx = entry.verified.transaction();
            if tx
                .output
                .iter()
                .any(|o| self.derivation.locate_script(&o.script_pubkey).is_some())
                || tx.input.iter().any(|i| self.owns(i.previous_output))
            {
                keep.insert(id);
            }
        }
        self.txs.retain(|id, _| keep.contains(id));
    }
}
