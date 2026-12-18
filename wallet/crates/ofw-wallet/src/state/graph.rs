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
    parents: BTreeMap<Txid, usize>,
    next_spenders: BTreeMap<Txid, Vec<Txid>>,
    blockers: BTreeMap<Txid, usize>,
    ready: BTreeSet<Rank>,
    deferred: BTreeSet<Rank>,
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
                *order.blockers.entry(pair[0]).or_default() += 1;
            }
        }
        for (&id, tx) in &wallet.txs {
            let mut waiting = 0;
            for op in inputs(tx) {
                if wallet.txs.contains_key(&op.txid) {
                    order.children.entry(op.txid).or_default().push(id);
                    waiting += 1;
                }
            }
            if waiting == 0 {
                order.queue(wallet, id);
            } else {
                order.parents.insert(id, waiting);
            }
        }
        order
    }

    fn queue(&mut self, wallet: &WalletState, id: Txid) {
        let key = rank(&wallet.txs[&id]);
        if self.blockers.get(&id).is_some_and(|&n| n > 0) {
            self.deferred.insert(key);
        } else {
            self.ready.insert(key);
        }
    }

    pub(super) fn next(&mut self, wallet: &WalletState) -> Option<Txid> {
        // An inconsistent claim can compete with its own ancestor. If only priority
        // edges prevent progress, a parent must win over its dependent child.
        let (_, _, _, id) = self.ready.pop_last().or_else(|| self.deferred.pop_last())?;
        for child in self.children.remove(&id).unwrap_or_default() {
            if release(&mut self.parents, child) {
                self.queue(wallet, child);
            }
        }
        for other in self.next_spenders.remove(&id).unwrap_or_default() {
            if release(&mut self.blockers, other) {
                let key = rank(&wallet.txs[&other]);
                if self.deferred.remove(&key) {
                    self.ready.insert(key);
                }
            }
        }
        Some(id)
    }
}

fn release(counts: &mut BTreeMap<Txid, usize>, id: Txid) -> bool {
    let n = counts.get_mut(&id).expect("every dependency was counted");
    *n -= 1;
    *n == 0
}
