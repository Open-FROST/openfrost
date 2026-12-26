//! Reduce current observations to wallet records without filtering foreign evidence.

use crate::{
    convert, inconsistent,
    scan::{Observed, Round},
    SyncError,
};
use bitcoin::{OutPoint, Txid};
use ofw_core_rpc::{TxCategory, WalletTxEntry, WalletTxRaw};
use ofw_wallet::{StoredTx, SyncUpdate, WalletState};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) struct Status {
    trusted: bool,
    pub conflicted: bool,
    rivals: BTreeSet<Txid>,
}

impl Status {
    fn reported_conflict(raw: &WalletTxRaw, entries: &[WalletTxEntry]) -> bool {
        // Core omits change-only details from gettransaction.
        raw.confirmations < 0
            || raw.abandoned == Some(true)
            || raw.replaced_by_txid.is_some()
            || !raw.mempool_conflicts.is_empty()
            || entries.iter().any(|e| {
                e.abandoned == Some(true)
                    || e.category == TxCategory::Orphan
                    || e.replaced_by_txid.is_some()
                    || !e.mempool_conflicts.is_empty()
            })
    }

    pub fn read(
        raw: &WalletTxRaw,
        entries: &[WalletTxEntry],
        remaining: &mut usize,
    ) -> Result<Self, SyncError> {
        let mut rivals = BTreeSet::new();
        let ids = raw
            .wallet_conflicts
            .iter()
            .chain(entries.iter().flat_map(|e| &e.wallet_conflicts));
        for &id in ids {
            // Core repeats the same list in every entry and in the transaction reply.
            if rivals.insert(convert::id(id)) {
                *remaining = remaining.checked_sub(1).ok_or(SyncError::SyncIncomplete)?;
            }
        }
        let conflicted = Self::reported_conflict(raw, entries);
        let trusted =
            raw.trusted == Some(true) && !entries.iter().any(|e| e.trusted == Some(false));
        Ok(Self {
            trusted,
            conflicted,
            rivals,
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Evidence {
    Pending,
    Live,
    Trusted,
    Confirmed,
}

impl Observed {
    fn spends_unspent(&self, unspent: &BTreeSet<OutPoint>) -> bool {
        self.verified
            .transaction()
            .input
            .iter()
            .any(|i| unspent.contains(&i.previous_output))
    }

    fn record(self, evidence: &BTreeMap<Txid, Evidence>) -> StoredTx {
        if let Some((height, hash)) = self.anchor {
            return StoredTx::core_confirmed(self.verified, height, hash);
        }
        let Some(&rank) = evidence.get(&self.verified.txid()) else {
            return StoredTx::conflicted(self.verified);
        };
        if self
            .status
            .rivals
            .iter()
            .filter_map(|id| evidence.get(id))
            .any(|&e| e > rank)
        {
            return StoredTx::conflicted(self.verified);
        }
        StoredTx::pending(self.verified, rank >= Evidence::Live, self.status.trusted)
    }
}

impl Round {
    fn evidence(&self) -> Result<BTreeMap<Txid, Evidence>, SyncError> {
        let funding: BTreeSet<_> = self.unspent.iter().map(|op| op.txid).collect();
        let mut evidence = BTreeMap::new();
        for (&id, t) in &self.transactions {
            let spends_unspent = t.spends_unspent(&self.unspent);
            let rank = if t.anchor.is_some() {
                if spends_unspent {
                    return Err(inconsistent());
                }
                Evidence::Confirmed
            } else if spends_unspent || t.status.conflicted {
                continue;
            } else if t.status.trusted {
                Evidence::Trusted
            } else if funding.contains(&id) {
                Evidence::Live
            } else {
                Evidence::Pending
            };
            evidence.insert(id, rank);
        }
        Ok(evidence)
    }

    pub(crate) fn classify(mut self, w: &WalletState) -> Result<SyncUpdate, SyncError> {
        let common = self.fork.unwrap_or(w.tip().0);
        self.conflict_reward_spends(w, common);
        let evidence = self.evidence()?;
        let listed: BTreeMap<_, _> = self
            .transactions
            .into_iter()
            .map(|(id, tx)| (id, tx.record(&evidence)))
            .collect();
        let ancestors = pending_ancestors(w, &listed, common);
        let mut changes = Vec::new();
        for (id, old) in w.txs() {
            if listed.contains_key(id) || old.anchor().is_some_and(|a| a.height <= common) {
                continue;
            }
            let pending = old.anchor().is_none() && !old.server_conflicted();
            if pending && w.transactions().contains_key(id) {
                changes.push(StoredTx::conflicted(old.verified().clone()));
            } else if ancestors.contains(id)
                || (pending && (old.active_mempool() || old.source_trusted()))
            {
                changes.push(StoredTx::pending(old.verified().clone(), false, false));
            }
        }
        changes.extend(listed.into_values());
        Ok(match self.fork {
            Some(common) => SyncUpdate::core_reorg(self.tip, common, changes),
            None => SyncUpdate::core(self.tip, changes),
        })
    }
}

// A pending child is newer evidence than a foreign ancestor's stored conflict.
// Walk shared ancestry once and stop at current reports and surviving anchors.
fn pending_ancestors(
    w: &WalletState,
    listed: &BTreeMap<Txid, StoredTx>,
    common: u64,
) -> BTreeSet<Txid> {
    let mut todo: Vec<_> = listed
        .values()
        .filter(|tx| tx.anchor().is_none() && !tx.server_conflicted())
        .collect();
    let mut ancestors = BTreeSet::new();
    while let Some(child) = todo.pop() {
        for input in &child.verified().transaction().input {
            let id = input.previous_output.txid;
            let Some(parent) = w.txs().get(&id) else {
                continue;
            };
            if !listed.contains_key(&id)
                && !w.transactions().contains_key(&id)
                && parent.anchor().is_none_or(|a| a.height > common)
                && ancestors.insert(id)
            {
                todo.push(parent);
            }
        }
    }
    ancestors
}
