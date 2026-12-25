//! Visit records in descending rank and settle each one's ancestors before it.

use std::collections::{btree_map::Entry, BTreeMap, BTreeSet};

use bitcoin::{OutPoint, Txid};

use super::relations::{inputs, Records, Relations};
use crate::{WalletError, WalletState, COINBASE_MATURITY};

/// Why a transaction appears only in history.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NonCanonicalReason {
    /// Another transaction claimed an input, or the transaction and its ancestors
    /// spend an input twice.
    Conflict,
    /// Stored input evidence disproved this transaction.
    Disproved,
    /// A coinbase input is too young for the next block.
    Immature,
    /// Counting this untrusted receipt would exceed the wallet value limit.
    Excluded,
    /// A backend conflict, disconnected anchor or evicted non-canonical ancestor.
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
    pub claims: BTreeSet<OutPoint>,
}

impl Selection {
    pub fn choose(
        wallet: &WalletState,
        edges: &Relations,
        confirmed: &Heights,
        excluded: &BTreeSet<Txid>,
    ) -> Result<Self, WalletError> {
        let records = &wallet.txs;
        let mut selected = Self::default();
        selected.reject_known(wallet, edges, confirmed, excluded);
        let mut ranked: Vec<_> = records.keys().copied().collect();
        ranked.sort_unstable_by_key(|&id| rank(records, confirmed, id));
        for id in ranked.into_iter().rev() {
            if !selected.reasons.contains_key(&id) {
                selected.settle(records, edges, confirmed, id);
                if let Some(Some(reason)) = selected.reasons.get_mut(&id) {
                    // It lost to its own ancestry, not to an earlier winner.
                    *reason = NonCanonicalReason::Conflict;
                }
            }
            if confirmed.contains_key(&id) && selected.reasons[&id].is_some() {
                return Err(WalletError::InvalidTransaction);
            }
        }
        Ok(selected)
    }

    fn reject_known(
        &mut self,
        wallet: &WalletState,
        edges: &Relations,
        confirmed: &Heights,
        excluded: &BTreeSet<Txid>,
    ) {
        for (&id, record) in &wallet.txs {
            // Keep the original report in case a fork removes the proof.
            let reason = if confirmed.contains_key(&id) {
                continue;
            } else if record.disproved {
                NonCanonicalReason::Disproved
            } else if record.server_conflicted {
                NonCanonicalReason::ServerConflicted
            } else if wallet.immature(record, confirmed) {
                NonCanonicalReason::Immature
            } else if excluded.contains(&id) {
                NonCanonicalReason::Excluded
            } else {
                continue;
            };
            // The first match above wins, also over an Ancestor mark from a visited parent.
            if self.reasons.insert(id, Some(reason)).is_none() {
                for &child in edges.children.get(&id).into_iter().flatten() {
                    self.reject(edges, child, NonCanonicalReason::Ancestor);
                }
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

    /// Settles undecided ancestors before their child, so no later walk reads any of
    /// them again. The walk goes on even after `root` loses, but it does not read
    /// through a lost record. The ancestors behind one keep their own turn.
    fn settle(&mut self, records: &Records, edges: &Relations, confirmed: &Heights, root: Txid) {
        let mut todo = vec![(root, false)];
        while let Some((id, ready)) = todo.pop() {
            #[cfg(test)]
            crate::state::bound_tests::visit();
            if self.reasons.contains_key(&id) {
                continue;
            }
            if ready {
                // A rejected parent would have rejected this record too.
                self.accept(records, edges, id);
                continue;
            }
            todo.push((id, true));
            let mut parents: Vec<_> = inputs(&records[&id])
                .map(|op| op.txid)
                .filter(|parent| records.contains_key(parent) && !self.reasons.contains_key(parent))
                .collect();
            // Two parents can be rivals, so the stronger one comes off the stack first.
            parents.sort_unstable_by_key(|&parent| rank(records, confirmed, parent));
            parents.dedup();
            todo.extend(parents.into_iter().map(|parent| (parent, false)));
        }
    }

    fn accept(&mut self, records: &Records, edges: &Relations, id: Txid) {
        self.reasons.insert(id, None);
        for op in inputs(&records[&id]) {
            // Accepting a spender rejects its rivals, so nothing claimed this input before.
            let fresh = self.claims.insert(op);
            debug_assert!(fresh);
            for &other in &edges.spenders[&op] {
                if other != id {
                    self.reject(edges, other, NonCanonicalReason::Conflict);
                }
            }
        }
    }
}
