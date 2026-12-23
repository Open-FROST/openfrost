//! Choose whole ancestry packages in descending rank, independently of traversal order.

use std::collections::{btree_map::Entry, BTreeMap, BTreeSet};

use bitcoin::{OutPoint, Txid};

use super::relations::{inputs, Records, Relations};
use crate::{WalletError, COINBASE_MATURITY};

/// Why a transaction appears only in history.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NonCanonicalReason {
    /// Another package claimed an input, or the package spends an input twice.
    Conflict,
    /// Stored input evidence disproved this transaction.
    Disproved,
    /// Counting this untrusted receipt would exceed the wallet value limit.
    Excluded,
    /// A backend conflict, disconnected anchor or preserved losing spend.
    ServerConflicted,
    /// A stored ancestor is outside the canonical set.
    Ancestor,
}

pub(super) type Heights = BTreeMap<Txid, u64>;

/// Each confirmed spend bounds all its ancestors. For a coinbase the latest
/// possible height also has to leave room for the maturity interval.
pub(super) fn heights(records: &Records, edges: &Relations) -> Result<Heights, WalletError> {
    let mut bounds = Heights::new();
    for &id in edges.parents_first.iter().rev() {
        let tx = &records[&id];
        if let Some(anchor) = tx.anchor {
            if bounds
                .insert(id, anchor.height)
                .is_some_and(|h| h < anchor.height)
            {
                return Err(WalletError::InvalidTransaction);
            }
        }
        let Some(&height) = bounds.get(&id) else {
            continue;
        };
        for op in inputs(tx) {
            let Some(parent) = records.get(&op.txid) else {
                continue;
            };
            let latest = height
                .checked_sub(maturity(parent))
                .ok_or(WalletError::InvalidTransaction)?;
            bounds
                .entry(op.txid)
                .and_modify(|h| *h = (*h).min(latest))
                .or_insert(latest);
        }
    }
    Ok(bounds)
}

pub(super) fn maturity(record: &crate::StoredTx) -> u64 {
    if record.verified.is_coinbase() {
        COINBASE_MATURITY
    } else {
        0
    }
}

fn rank(records: &Records, confirmed: &Heights, id: Txid) -> (bool, bool, bool, Txid) {
    let tx = &records[&id];
    (
        confirmed.contains_key(&id),
        tx.active_mempool,
        tx.source_trusted,
        id,
    )
}

#[derive(Default)]
pub(super) struct Selection {
    pub reasons: BTreeMap<Txid, Option<NonCanonicalReason>>,
    // Each input owes its priority to the record that brought the package in.
    pub claims: BTreeMap<OutPoint, Txid>,
}

impl Selection {
    pub fn choose(
        records: &Records,
        edges: &Relations,
        confirmed: &Heights,
        excluded: &BTreeSet<Txid>,
    ) -> Result<Self, WalletError> {
        let mut selected = Self::default();
        selected.reject_known(records, edges, excluded);
        let mut ranked: Vec<_> = records.keys().copied().collect();
        ranked.sort_unstable_by_key(|&id| rank(records, confirmed, id));
        for id in ranked.into_iter().rev() {
            if !selected.reasons.contains_key(&id) {
                if let Some(package) = selected.package(records, id) {
                    selected.accept(records, edges, id, package);
                } else {
                    selected.reject(edges, id, NonCanonicalReason::Conflict);
                }
            }
            if confirmed.contains_key(&id) && selected.reasons[&id].is_some() {
                return Err(WalletError::InvalidTransaction);
            }
        }
        Ok(selected)
    }

    fn reject_known(&mut self, records: &Records, edges: &Relations, excluded: &BTreeSet<Txid>) {
        let mut roots = Vec::new();
        for (&id, record) in records {
            let reason = if record.disproved {
                NonCanonicalReason::Disproved
            } else if record.server_conflicted {
                NonCanonicalReason::ServerConflicted
            } else if excluded.contains(&id) {
                NonCanonicalReason::Excluded
            } else {
                continue;
            };
            self.reasons.insert(id, Some(reason));
            roots.push(id);
        }
        for root in roots {
            for &child in edges.children.get(&root).into_iter().flatten() {
                self.reject(edges, child, NonCanonicalReason::Ancestor);
            }
        }
    }

    fn reject(&mut self, edges: &Relations, id: Txid, reason: NonCanonicalReason) {
        let mut todo = vec![(id, reason)];
        while let Some((next, why)) = todo.pop() {
            if let Entry::Vacant(slot) = self.reasons.entry(next) {
                slot.insert(Some(why));
                if let Some(children) = edges.children.get(&next) {
                    todo.extend(
                        children
                            .iter()
                            .map(|&id| (id, NonCanonicalReason::Ancestor)),
                    );
                }
            }
        }
    }

    fn package(&self, records: &Records, root: Txid) -> Option<BTreeSet<Txid>> {
        let mut package = BTreeSet::new();
        let mut claims = BTreeSet::new();
        let mut todo = vec![root];
        while let Some(id) = todo.pop() {
            if let Some(reason) = self.reasons.get(&id) {
                // Rejection already propagated to every descendant.
                debug_assert!(reason.is_none());
                continue;
            }
            if !package.insert(id) {
                continue;
            }
            for op in inputs(&records[&id]) {
                if self.claims.contains_key(&op) || !claims.insert(op) {
                    return None;
                }
                if records.contains_key(&op.txid) {
                    todo.push(op.txid);
                }
            }
        }
        Some(package)
    }

    fn accept(
        &mut self,
        records: &Records,
        edges: &Relations,
        root: Txid,
        package: BTreeSet<Txid>,
    ) {
        for id in package {
            self.reasons.insert(id, None);
            for op in inputs(&records[&id]) {
                self.claims.insert(op, root);
                for &other in &edges.spenders[&op] {
                    if other != id {
                        self.reject(edges, other, NonCanonicalReason::Conflict);
                    }
                }
            }
        }
    }
}
