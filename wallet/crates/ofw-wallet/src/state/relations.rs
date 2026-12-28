//! Stored dependencies and input contenders. Null coinbase inputs claim nothing.

use std::collections::{BTreeMap, BTreeSet};

use bitcoin::{OutPoint, Txid};

use crate::{StoredTx, WalletError, WalletState};

pub(super) type Records = BTreeMap<Txid, StoredTx>;

pub(super) fn inputs(tx: &StoredTx) -> impl Iterator<Item = OutPoint> + '_ {
    tx.verified
        .transaction()
        .input
        .iter()
        .map(|input| {
            #[cfg(test)]
            crate::state::bound_tests::read_input();
            input.previous_output
        })
        .filter(|op| !op.is_null())
}

#[derive(Default)]
pub(super) struct Relations {
    pub children: BTreeMap<Txid, Vec<Txid>>,
    pub spenders: BTreeMap<OutPoint, Vec<Txid>>,
    pub parents_first: Vec<Txid>,
}

impl Relations {
    pub fn new(records: &Records) -> Result<Self, WalletError> {
        let mut edges = Self::default();
        let mut waiting = BTreeMap::new();
        for (&id, tx) in records {
            let mut count = 0;
            for op in inputs(tx) {
                edges.spenders.entry(op).or_default().push(id);
                if records.contains_key(&op.txid) {
                    edges.children.entry(op.txid).or_default().push(id);
                    count += 1;
                }
            }
            if count == 0 {
                edges.parents_first.push(id);
            } else {
                waiting.insert(id, count);
            }
        }
        edges.order(waiting);
        if edges.parents_first.len() != records.len() {
            return Err(WalletError::InvalidTransaction);
        }
        Ok(edges)
    }

    // This traversal only computes ancestry bounds and trust. Rank never enters it.
    fn order(&mut self, mut waiting: BTreeMap<Txid, usize>) {
        let mut cursor = 0;
        while let Some(id) = self.parents_first.get(cursor) {
            cursor += 1;
            if let Some(children) = self.children.get(id) {
                for child in children {
                    let n = waiting.get_mut(child).expect("stored parent");
                    *n -= 1;
                    if *n == 0 {
                        self.parents_first.push(*child);
                    }
                }
            }
        }
    }
}

impl WalletState {
    pub(super) fn relevant(&self, entry: &StoredTx) -> bool {
        inputs(entry).any(|op| self.owns(op))
            || entry
                .verified
                .transaction()
                .output
                .iter()
                .any(|out| self.derivation.locate_script(&out.script_pubkey).is_some())
    }

    // Only disconnected incoming components may go. Even a foreign descendant
    // can pull a competing parent into the canonical set.
    pub(super) fn filter_incoming(&mut self, previous: &Self, mut edges: Relations) {
        let mut todo: Vec<_> = self
            .txs
            .iter()
            .filter(|(id, tx)| previous.txs.contains_key(*id) || self.relevant(tx))
            .map(|(&id, _)| id)
            .collect();
        let mut keep = BTreeSet::new();
        while let Some(id) = todo.pop() {
            if !keep.insert(id) {
                continue;
            }
            if let Some(children) = edges.children.remove(&id) {
                todo.extend(children);
            }
            for op in inputs(&self.txs[&id]) {
                if self.txs.contains_key(&op.txid) {
                    todo.push(op.txid);
                }
                if let Some(rivals) = edges.spenders.remove(&op) {
                    todo.extend(rivals);
                }
            }
        }
        self.txs.retain(|id, _| keep.contains(id));
    }
}
