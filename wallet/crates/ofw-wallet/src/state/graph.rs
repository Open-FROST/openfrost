//! Retain the input evidence for wallet transactions and order competing spends.

use std::collections::{BTreeMap, BTreeSet};

use bitcoin::{OutPoint, Txid};

use crate::{StoredTx, WalletState};

type Rank = (bool, bool, bool, Txid);

fn rank(tx: &StoredTx) -> Rank {
    (
        tx.anchor.is_some(),
        tx.active_mempool,
        tx.source_trusted,
        tx.verified.txid(),
    )
}

fn inputs(tx: &StoredTx) -> impl Iterator<Item = OutPoint> + '_ {
    tx.verified
        .transaction()
        .input
        .iter()
        .map(|i| i.previous_output)
        .filter(|op| !op.is_null())
}

impl WalletState {
    pub(super) fn relevant(&self, entry: &StoredTx) -> bool {
        inputs(entry).any(|op| self.owns(op)) || self.pays_wallet(entry)
    }

    pub(super) fn pays_wallet(&self, entry: &StoredTx) -> bool {
        entry
            .verified
            .transaction()
            .output
            .iter()
            .any(|o| self.derivation.locate_script(&o.script_pubkey).is_some())
    }

    fn spenders(&self) -> BTreeMap<OutPoint, Vec<Txid>> {
        let mut rivals = BTreeMap::<_, Vec<_>>::new();
        for (&id, tx) in &self.txs {
            if !tx.server_conflicted {
                for op in inputs(tx) {
                    rivals.entry(op).or_default().push(id);
                }
            }
        }
        rivals
    }

    /// Walk backwards from wallet history. A foreign parent or a competing spender
    /// can determine the fate of an entire branch. Visit each input group only once.
    pub(super) fn filter_relevant(&mut self) {
        let mut rivals = self.spenders();
        let mut todo: Vec<_> = self
            .txs
            .iter()
            .filter(|(_, tx)| self.relevant(tx))
            .map(|(&id, _)| id)
            .collect();
        let mut keep = BTreeSet::new();
        while let Some(id) = todo.pop() {
            if !keep.insert(id) {
                continue;
            }
            for op in inputs(&self.txs[&id]) {
                if self.txs.contains_key(&op.txid) {
                    todo.push(op.txid);
                }
                if let Some(others) = rivals.remove(&op) {
                    todo.extend(others);
                }
            }
        }
        self.txs.retain(|id, _| keep.contains(id));
    }
}

/// Parent edges are mandatory. Each input also orders its contenders from strongest to
/// weakest. A contender that loses on another input lets the next one try.
#[derive(Default)]
pub(super) struct Order {
    children: BTreeMap<Txid, Vec<Txid>>,
    next_spenders: BTreeMap<Txid, Vec<Txid>>,
    waiting: BTreeMap<Txid, usize>,
    ready: BTreeSet<Rank>,
}

impl Order {
    pub(super) fn new(wallet: &WalletState) -> Self {
        let mut order = Self::default();
        for mut contenders in wallet.spenders().into_values() {
            contenders.sort_unstable_by_key(|id| rank(&wallet.txs[id]));
            for pair in contenders.windows(2) {
                order
                    .next_spenders
                    .entry(pair[1])
                    .or_default()
                    .push(pair[0]);
                *order.waiting.entry(pair[0]).or_default() += 1;
            }
        }
        for (&id, tx) in &wallet.txs {
            let waiting = order.waiting.entry(id).or_default();
            for op in inputs(tx) {
                if wallet.txs.contains_key(&op.txid) {
                    order.children.entry(op.txid).or_default().push(id);
                    *waiting += 1;
                }
            }
            if *waiting == 0 {
                order.ready.insert(rank(tx));
            }
        }
        order
    }

    pub(super) fn next(&mut self, wallet: &WalletState) -> Option<Txid> {
        if self.ready.is_empty() && !self.next_spenders.is_empty() {
            self.break_cycles(wallet);
        }
        let (_, _, _, id) = self.ready.pop_last()?;
        for child in self.children.remove(&id).unwrap_or_default() {
            self.release(wallet, child);
        }
        for other in self.next_spenders.remove(&id).unwrap_or_default() {
            self.release(wallet, other);
        }
        Some(id)
    }

    fn release(&mut self, wallet: &WalletState, id: Txid) {
        let count = self
            .waiting
            .get_mut(&id)
            .expect("every dependency was counted");
        *count -= 1;
        if *count == 0 {
            self.ready.insert(rank(&wallet.txs[&id]));
        }
    }

    /// A child can contest an input its own parent needs. Relax only priority
    /// edges on cycles. Otherwise a stalled parent could make an unrelated rival win.
    fn break_cycles(&mut self, wallet: &WalletState) {
        let components = self.components();
        let mut released = Vec::new();
        for (id, others) in &mut self.next_spenders {
            others.retain(|other| {
                if components[id] == components[other] {
                    released.push(*other);
                    return false;
                }
                true
            });
        }
        for id in released {
            self.release(wallet, id);
        }
    }

    /// Kosaraju's two passes only run if ranking and ancestry disagree. Use
    /// explicit stacks so a long chain cannot exhaust the call stack.
    fn components(&self) -> BTreeMap<Txid, Txid> {
        let mut reverse = BTreeMap::<Txid, Vec<Txid>>::new();
        for (&id, edges) in self.children.iter().chain(&self.next_spenders) {
            for &next in edges {
                reverse.entry(next).or_default().push(id);
            }
        }
        let mut groups = BTreeMap::new();
        for root in self.postorder().into_iter().rev() {
            let mut todo = vec![root];
            while let Some(id) = todo.pop() {
                if let std::collections::btree_map::Entry::Vacant(entry) = groups.entry(id) {
                    entry.insert(root);
                    todo.extend(reverse.remove(&id).unwrap_or_default());
                }
            }
        }
        groups
    }

    fn postorder(&self) -> Vec<Txid> {
        let mut visited = BTreeSet::new();
        let mut order = Vec::new();
        for &root in self.children.keys().chain(self.next_spenders.keys()) {
            let mut stack = vec![(root, false)];
            while let Some((id, done)) = stack.pop() {
                if done {
                    order.push(id);
                } else if visited.insert(id) {
                    stack.push((id, true));
                    for edges in [&self.children, &self.next_spenders] {
                        if let Some(next) = edges.get(&id) {
                            stack.extend(next.iter().map(|&child| (child, false)));
                        }
                    }
                }
            }
        }
        order
    }
}
