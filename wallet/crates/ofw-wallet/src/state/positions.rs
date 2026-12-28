//! Check whether the same-block ancestors fit before every proved position.

use std::collections::{BTreeMap, BTreeSet};

use bitcoin::Txid;

use super::canonical::{maturity, Heights};
use super::relations::{inputs, Relations};
use crate::{WalletError, WalletError::InvalidTransaction, WalletState};

// The genesis reward is fixed, so no wallet reward can be there.
const FIRST_REWARD_HEIGHT: u64 = 1;

impl WalletState {
    pub(super) fn validate_positions(
        &self,
        latest: &Heights,
        edges: &Relations,
    ) -> Result<(), WalletError> {
        let occupied = self.anchored_rewards();
        self.check_reward_slots(latest, &occupied)?;
        let fixed = self.fixed_heights(latest, edges, &occupied)?;
        let mut entries = Vec::new();
        for (&id, &height) in &fixed {
            let record = &self.txs[&id];
            // Reward slots were checked separately, including flexible heights.
            if record.verified.is_coinbase() {
                continue;
            }
            let position = record.anchor.and_then(|a| a.position(false));
            entries.push((height, position, id));
        }
        // Place the ancestors with the tightest deadline first. Unconstrained
        // transactions can use remaining gaps or follow the last proved position.
        entries.sort_unstable_by_key(|&(h, pos, _)| (h, pos.is_none(), pos));
        for block in entries.chunk_by(|a, b| a.0 == b.0) {
            let mut order = BlockOrder::new();
            for &(height, _, id) in block {
                order.place(self, &fixed, height, id)?;
            }
        }
        Ok(())
    }

    fn anchored_rewards(&self) -> BTreeSet<u64> {
        self.txs
            .values()
            .filter(|tx| tx.verified.is_coinbase())
            .filter_map(|tx| tx.anchor.map(|a| a.height))
            .collect()
    }

    // Every implied reward needs position zero in a distinct block by its
    // maturity deadline. The earliest free slot leaves all later choices open.
    fn check_reward_slots(
        &self,
        latest: &Heights,
        occupied: &BTreeSet<u64>,
    ) -> Result<(), WalletError> {
        let implied = |id| self.txs[id].verified.is_coinbase() && self.txs[id].anchor.is_none();
        let mut deadlines: Vec<_> = latest
            .iter()
            .filter(|(id, _)| implied(*id))
            .map(|(_, &height)| height)
            .collect();
        deadlines.sort_unstable();
        let mut next = FIRST_REWARD_HEIGHT;
        for deadline in deadlines {
            while occupied.contains(&next) {
                next += 1;
            }
            if next > deadline {
                return Err(InvalidTransaction);
            }
            next += 1;
        }
        Ok(())
    }

    // A bound from a child is not itself a block position. Only force a
    // missing anchor into that block when its ancestors leave no earlier choice.
    // Implied rewards that compete for one height all start at the first free one.
    fn fixed_heights(
        &self,
        latest: &Heights,
        edges: &Relations,
        occupied: &BTreeSet<u64>,
    ) -> Result<Heights, WalletError> {
        let free = (FIRST_REWARD_HEIGHT..).find(|h| !occupied.contains(h));
        let reward = free.ok_or(InvalidTransaction)?;
        let mut earliest = Heights::new();
        for &id in &edges.parents_first {
            let Some(&upper) = latest.get(&id) else {
                continue;
            };
            let tx = &self.txs[&id];
            let first = if tx.verified.is_coinbase() { reward } else { 1 };
            let mut lower = tx.anchor.map_or(first, |a| a.height);
            for op in inputs(tx) {
                if let Some(&height) = earliest.get(&op.txid) {
                    let delay = maturity(&self.txs[&op.txid]);
                    lower = lower.max(height.checked_add(delay).ok_or(InvalidTransaction)?);
                }
            }
            if lower > upper {
                return Err(InvalidTransaction);
            }
            earliest.insert(id, lower);
        }
        earliest.retain(|id, height| latest[id] == *height);
        Ok(earliest)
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

    fn place(
        &mut self,
        wallet: &WalletState,
        fixed: &Heights,
        height: u64,
        root: Txid,
    ) -> Result<(), WalletError> {
        // An explicit stack keeps long chains independent of the call stack.
        let mut stack = vec![(root, false)];
        while let Some((id, ready)) = stack.pop() {
            if self.placed.contains_key(&id) {
                continue;
            }
            let record = &wallet.txs[&id];
            let parents = inputs(record)
                .map(|op| op.txid)
                .filter(|id| fixed.get(id) == Some(&height));
            if !ready {
                stack.push((id, true));
                stack.extend(parents.map(|parent| (parent, false)));
                continue;
            }
            let coinbase = record.verified.is_coinbase();
            let slot = record.anchor.and_then(|a| a.position(coinbase));
            self.reserve(id, self.minimum(coinbase, parents)?, slot)?;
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
