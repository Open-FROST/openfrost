//! Eviction removes evidence. Rebuild decisions from the surviving reports.

use std::cmp::Reverse;
use std::collections::BTreeSet;

use bitcoin::{Address, ScriptBuf, Txid};

use super::relations::{inputs, Relations};
use super::value::Resolution;
use super::Views;
use crate::{
    Bip329Type, SyncReport, SyncUpdate, SyncWarning, WalletError, WalletState, MAX_SNAPSHOT_BYTES,
};

#[derive(Default)]
struct Protection {
    keep: BTreeSet<Txid>,
    address_labeled: BTreeSet<Txid>,
    live_spends: BTreeSet<Txid>,
}

struct Budget {
    raw: usize,
    encoded: usize,
}

impl Budget {
    fn fits(&self, update: &SyncUpdate) -> bool {
        self.raw <= update.max_untrusted_bytes && self.encoded <= MAX_SNAPSHOT_BYTES
    }
}

impl WalletState {
    pub(super) fn enforce_limits(
        &mut self,
        update: &SyncUpdate,
    ) -> Result<SyncReport, WalletError> {
        let edges = Relations::new(&self.txs)?;
        let before = self.resolve(&edges)?;
        let count = self.evict(update, &edges, &before)?;
        if count == 0 {
            self.finish(before)?;
            return Ok(SyncReport::default());
        }
        self.rebuild()?;
        Ok(SyncReport {
            warnings: vec![SyncWarning::EvictedUntrusted { count }],
        })
    }

    fn evict(
        &mut self,
        update: &SyncUpdate,
        edges: &Relations,
        before: &Resolution,
    ) -> Result<usize, WalletError> {
        let protection = self.protected(update, &before.views);
        let mut budget = Budget {
            raw: 0,
            encoded: self.snapshot_len(),
        };
        let candidates = self.candidates(&protection, before, &mut budget);
        let initial = self.txs.len();
        let mut orphaned = BTreeSet::new();
        for id in candidates {
            if budget.fits(update) {
                break;
            }
            let removed = self.remove_branch(id, edges, &protection.keep, &mut budget);
            self.preserve_lost_conflicts(removed, edges, &before.views, &mut orphaned, &mut budget);
        }
        if !budget.fits(update) {
            return Err(WalletError::SnapshotFull);
        }
        Ok(initial - self.txs.len())
    }

    fn candidates(
        &self,
        protection: &Protection,
        before: &Resolution,
        budget: &mut Budget,
    ) -> impl Iterator<Item = Txid> {
        let (mut excluded, mut other, mut address, mut spends) =
            (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for (&id, tx) in &self.txs {
            if protection.keep.contains(&id) {
                continue;
            }
            budget.raw += tx.verified.raw_bytes().len();
            if before.excluded.contains(&id) {
                excluded.push(id);
            } else if protection.live_spends.contains(&id) {
                spends.push(id);
            } else if protection.address_labeled.contains(&id) {
                address.push(id);
            } else {
                other.push(id);
            }
        }
        spends.sort_unstable_by_key(|&id| (Reverse(self.txs[&id].verified.raw_bytes().len()), id));
        [excluded, other, address, spends].into_iter().flatten()
    }

    fn remove_branch(
        &mut self,
        root: Txid,
        edges: &Relations,
        keep: &BTreeSet<Txid>,
        budget: &mut Budget,
    ) -> Vec<Txid> {
        let mut removed = Vec::new();
        let mut todo = vec![root];
        while let Some(id) = todo.pop() {
            // A pinned transaction can outlive unverified foreign funding.
            if keep.contains(&id) {
                continue;
            }
            if let Some(tx) = self.txs.remove(&id) {
                budget.raw -= tx.verified.raw_bytes().len();
                budget.encoded -= tx.snapshot_len();
                removed.push(id);
                if let Some(children) = edges.children.get(&id) {
                    todo.extend(children);
                }
            }
        }
        removed
    }

    // A kept non-canonical transaction that loses an ancestor to eviction stays
    // non-canonical across rebuild and reload until a new report replaces it.
    // Selection fails if a confirmed record is not canonical, so no anchor is lost here.
    fn preserve_lost_conflicts(
        &mut self,
        removed: Vec<Txid>,
        edges: &Relations,
        views: &Views,
        orphaned: &mut BTreeSet<Txid>,
        budget: &mut Budget,
    ) {
        let mut todo: Vec<_> = removed
            .into_iter()
            .flat_map(|id| edges.children.get(&id).into_iter().flatten().copied())
            .collect();
        while let Some(id) = todo.pop() {
            if !orphaned.insert(id) {
                continue;
            }
            if let Some(tx) = self.txs.get_mut(&id) {
                if views.summaries[&id].conflicted && !tx.server_conflicted && !tx.disproved {
                    let old_len = tx.snapshot_len();
                    tx.disconnect();
                    // A bare conflict is the shortest status, so the record cannot grow.
                    budget.encoded -= old_len - tx.snapshot_len();
                }
            }
            if let Some(children) = edges.children.get(&id) {
                todo.extend(children);
            }
        }
    }

    fn protected(&self, update: &SyncUpdate, views: &Views) -> Protection {
        let mut protection = self.labeled_transactions();
        for (&id, record) in &self.txs {
            let summary = &views.summaries[&id];
            // A server can invent both halves of a receipt and spend pair.
            // Prefer unvouched spends of trusted wallet outputs without pinning them.
            let live_spend = !summary.conflicted
                && inputs(record).all(|op| self.owns(op) && views.summaries[&op.txid].trusted);
            if summary.trusted || update.broadcast_txids.contains(&id) {
                protection.keep.insert(id);
            } else if live_spend {
                protection.live_spends.insert(id);
            }
        }
        self.keep_wallet_funding(&mut protection.keep);
        protection
    }

    fn keep_wallet_funding(&self, keep: &mut BTreeSet<Txid>) {
        let mut todo: Vec<_> = keep.iter().copied().collect();
        while let Some(id) = todo.pop() {
            if let Some(record) = self.txs.get(&id) {
                for op in inputs(record) {
                    if self.owns(op) && keep.insert(op.txid) {
                        todo.push(op.txid);
                    }
                }
            }
        }
    }

    fn labeled_transactions(&self) -> Protection {
        let mut protection = Protection::default();
        let mut scripts = BTreeSet::new();
        for label in self.labels.records() {
            match label.record_type {
                Bip329Type::Tx | Bip329Type::Input | Bip329Type::Output => {
                    let reference = label.reference.split(':').next().unwrap_or_default();
                    if let Ok(id) = reference.parse::<Txid>() {
                        protection.keep.insert(id);
                    }
                }
                Bip329Type::Addr => {
                    if let Ok(addr) = label
                        .reference
                        .parse::<Address<_>>()
                        .and_then(|a| a.require_network(self.network().to_bitcoin_network()))
                    {
                        scripts.insert(addr.script_pubkey());
                    }
                }
                _ => {}
            }
        }
        if !scripts.is_empty() {
            self.include_address_labels(&scripts, &mut protection.address_labeled);
        }
        protection
    }

    fn include_address_labels(&self, scripts: &BTreeSet<ScriptBuf>, ids: &mut BTreeSet<Txid>) {
        for (&id, tx) in &self.txs {
            if tx
                .verified
                .transaction()
                .output
                .iter()
                .any(|out| scripts.contains(&out.script_pubkey))
            {
                ids.insert(id);
            }
        }
    }
}
