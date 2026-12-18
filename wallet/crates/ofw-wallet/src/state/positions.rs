//! Check whether the same-block ancestors fit before every proved position.

use std::collections::{BTreeMap, BTreeSet};

use bitcoin::Txid;

use crate::{WalletError, WalletError::InvalidTransaction, WalletState};

impl WalletState {
    pub(super) fn validate_positions(&self) -> Result<(), WalletError> {
        let mut entries = Vec::new();
        for (&id, record) in &self.txs {
            if let Some(anchor) = record.anchor {
                let position = anchor.position(record.verified.is_coinbase());
                entries.push((anchor.height, position, id));
            }
        }
        // Place the ancestors with the tightest deadline first. Unconstrained
        // transactions can use remaining gaps or follow the last proved position.
        entries.sort_unstable_by_key(|&(h, pos, _)| (h, pos.is_none(), pos));
        for block in entries.chunk_by(|a, b| a.0 == b.0) {
            let mut order = BlockOrder::new();
            for &(height, _, id) in block {
                order.place(self, height, id)?;
            }
        }
        Ok(())
    }

    fn block_parents(&self, height: u64, id: Txid) -> impl Iterator<Item = Txid> + '_ {
        self.txs[&id]
            .verified
            .transaction()
            .input
            .iter()
            .filter(|input| !input.previous_output.is_null())
            .map(|input| input.previous_output.txid)
            .filter(move |parent| {
                self.txs
                    .get(parent)
                    .and_then(|tx| tx.anchor)
                    .is_some_and(|a| a.height == height)
            })
    }
}

struct BlockOrder {
    placed: BTreeMap<Txid, u64>,
    // Inclusive free intervals keyed by their end. A large index never requires a linear scan.
    free: BTreeMap<u64, u64>,
}

impl BlockOrder {
    fn new() -> Self {
        Self {
            placed: BTreeMap::new(),
            free: BTreeMap::from([(u64::MAX, 0)]),
        }
    }

    fn place(&mut self, wallet: &WalletState, height: u64, root: Txid) -> Result<(), WalletError> {
        // An explicit stack keeps long chains independent of the call stack.
        let mut stack = vec![(root, false)];
        let mut visiting = BTreeSet::new();
        while let Some((id, ready)) = stack.pop() {
            if self.placed.contains_key(&id) {
                continue;
            }
            let parents = wallet.block_parents(height, id);
            if !ready {
                if !visiting.insert(id) {
                    return Err(InvalidTransaction);
                }
                stack.push((id, true));
                stack.extend(parents.map(|parent| (parent, false)));
                continue;
            }
            let record = &wallet.txs[&id];
            let coinbase = record.verified.is_coinbase();
            let fixed = record
                .anchor
                .expect("same-block transaction")
                .position(coinbase);
            self.reserve(id, self.minimum(coinbase, parents)?, fixed)?;
        }
        Ok(())
    }

    fn minimum(
        &self,
        coinbase: bool,
        parents: impl Iterator<Item = Txid>,
    ) -> Result<u64, WalletError> {
        let mut minimum = u64::from(!coinbase);
        for parent in parents {
            let next = self.placed[&parent]
                .checked_add(1)
                .ok_or(InvalidTransaction)?;
            minimum = minimum.max(next);
        }
        Ok(minimum)
    }

    fn reserve(&mut self, id: Txid, minimum: u64, fixed: Option<u64>) -> Result<(), WalletError> {
        let lower = minimum.max(fixed.unwrap_or_default());
        let (&end, &start) = self.free.range(lower..).next().ok_or(InvalidTransaction)?;
        let position = start.max(lower);
        if fixed.is_some_and(|index| index != position) {
            return Err(InvalidTransaction);
        }
        self.free.remove(&end);
        if start < position {
            self.free.insert(position - 1, start);
        }
        if position < end {
            self.free.insert(end, position + 1);
        }
        self.placed.insert(id, position);
        Ok(())
    }
}
