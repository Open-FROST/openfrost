//! Evict whole descendant branches without changing any retained decision.

use std::collections::BTreeSet;

use bitcoin::{Address, ScriptBuf, Txid};

use super::relations::{inputs, Relations};
use super::value::Resolution;
use super::Views;
use crate::{
    Bip329Type, SyncReport, SyncUpdate, SyncWarning, WalletError, WalletState, MAX_SNAPSHOT_BYTES,
};

impl WalletState {
    pub(super) fn enforce_limits(
        &mut self,
        update: &SyncUpdate,
    ) -> Result<SyncReport, WalletError> {
        let before = self.resolve()?;
        let initial = self.txs.len();
        self.evict(update, &before)?;
        self.check_size()?;
        let count = initial - self.txs.len();
        let mut report = SyncReport::default();
        if count == 0 {
            self.finish(before)?;
        } else {
            let after = self.resolve()?;
            debug_assert!(same_decisions(&before, &after));
            self.finish(after)?;
            report
                .warnings
                .push(SyncWarning::EvictedUntrusted { count });
        }
        Ok(report)
    }

    fn evict(&mut self, update: &SyncUpdate, before: &Resolution) -> Result<(), WalletError> {
        let keep = self.protected(update, &before.views);
        let candidates: Vec<_> = self
            .txs
            .keys()
            .filter(|id| !keep.contains(*id))
            .copied()
            .collect();
        let bytes: usize = candidates.iter().map(|id| self.raw_size(*id)).sum();
        let excess = bytes.saturating_sub(update.max_untrusted_bytes);
        let oversized = self.snapshot_len() > MAX_SNAPSHOT_BYTES;
        if excess == 0 && !oversized {
            return Ok(());
        }
        let edges = Relations::new(&self.txs)?;
        let mut remove = self.raw_evictions(&edges, &candidates, excess);
        if oversized {
            self.fit_snapshot(&edges, &candidates, before, &mut remove);
        }
        if !before.excluded.is_empty() && !self.stable(before, &remove)? {
            remove =
                self.value_evictions(&edges, &candidates, before, update.max_untrusted_bytes)?;
        }
        self.remove_records(&remove, before);
        Ok(())
    }

    fn raw_size(&self, id: Txid) -> usize {
        self.txs[&id].verified.raw_bytes().len()
    }

    fn raw_evictions(
        &self,
        edges: &Relations,
        candidates: &[Txid],
        mut excess: usize,
    ) -> BTreeSet<Txid> {
        let mut remove = BTreeSet::new();
        for &id in candidates {
            if excess == 0 {
                break;
            }
            for next in descendants(edges, id, &remove) {
                excess = excess.saturating_sub(self.raw_size(next));
                remove.insert(next);
            }
        }
        remove
    }

    // Encoded length can also change when a retained record loses its mempool
    // flags. Search whole branch prefixes using the actual snapshot encoder.
    fn fit_snapshot(
        &self,
        edges: &Relations,
        candidates: &[Txid],
        before: &Resolution,
        remove: &mut BTreeSet<Txid>,
    ) {
        let extra = |n| {
            let mut trial = remove.clone();
            for &id in &candidates[..n] {
                trial.extend(descendants(edges, id, &trial));
            }
            trial
        };
        let mut low = 0;
        let mut high = candidates.len();
        while low < high {
            let mid = low + (high - low) / 2;
            if self.fits_without(&extra(mid), before) {
                high = mid;
            } else {
                low = mid + 1;
            }
        }
        *remove = extra(low);
    }

    fn fits_without(&self, removed: &BTreeSet<Txid>, before: &Resolution) -> bool {
        let mut trial = self.clone();
        trial.remove_records(removed, before);
        trial.snapshot_len() <= MAX_SNAPSHOT_BYTES
    }

    fn stable(&self, before: &Resolution, removed: &BTreeSet<Txid>) -> Result<bool, WalletError> {
        let mut trial = self.clone();
        trial.remove_records(removed, before);
        Ok(same_decisions(before, &trial.resolve()?))
    }

    // A retained exclusion can depend on another receipt. Prefer evicting
    // the excluded claim itself, then retain only evidence needed for stability.
    fn value_evictions(
        &self,
        edges: &Relations,
        candidates: &[Txid],
        before: &Resolution,
        limit: usize,
    ) -> Result<BTreeSet<Txid>, WalletError> {
        let mut order = candidates.to_vec();
        order.sort_by_key(|id| !before.excluded.contains(id));
        let mut eligible: BTreeSet<_> = order.iter().copied().collect();
        let mut remove = BTreeSet::new();
        for id in order {
            let pending: usize = eligible.iter().map(|id| self.raw_size(*id)).sum();
            if pending <= limit && self.fits_without(&remove, before) {
                break;
            }
            if remove.contains(&id) {
                continue;
            }
            let branch = descendants(edges, id, &remove);
            let trial = remove.union(&branch).copied().collect();
            if self.stable(before, &trial)? {
                eligible.retain(|id| !branch.contains(id));
                remove = trial;
            } else {
                eligible.remove(&id);
            }
        }
        Ok(remove)
    }

    fn remove_records(&mut self, removed: &BTreeSet<Txid>, before: &Resolution) {
        if removed.is_empty() {
            return;
        }
        self.txs.retain(|id, _| !removed.contains(id));
        for (id, record) in &mut self.txs {
            if !before.views.summaries[id].conflicted {
                continue;
            }
            // A child may have pulled in a weaker parent. Preserve the decisions
            // made by that whole package when its priority disappears.
            let lost = inputs(record).any(|op| {
                before
                    .selected
                    .claims
                    .get(&op)
                    .is_some_and(|root| removed.contains(root))
            });
            if lost {
                record.disconnect();
            }
        }
    }

    fn protected(&self, update: &SyncUpdate, views: &Views) -> BTreeSet<Txid> {
        let mut keep = self.labeled_transactions();
        for (&id, record) in &self.txs {
            let summary = &views.summaries[&id];
            let live_spend = !summary.conflicted
                && record
                    .verified
                    .transaction()
                    .input
                    .iter()
                    .any(|i| self.owns(i.previous_output));
            if summary.trusted || update.broadcast_txids.contains(&id) || live_spend {
                keep.insert(id);
            }
        }
        self.keep_funding(&mut keep);
        keep
    }

    fn keep_funding(&self, keep: &mut BTreeSet<Txid>) {
        let mut todo: Vec<_> = keep.iter().copied().collect();
        while let Some(id) = todo.pop() {
            if let Some(record) = self.txs.get(&id) {
                for op in inputs(record) {
                    if self.txs.contains_key(&op.txid) && keep.insert(op.txid) {
                        todo.push(op.txid);
                    }
                }
            }
        }
    }

    fn labeled_transactions(&self) -> BTreeSet<Txid> {
        let mut ids = BTreeSet::new();
        let mut scripts = BTreeSet::new();
        for label in self.labels.records() {
            match label.record_type {
                Bip329Type::Tx | Bip329Type::Input | Bip329Type::Output => {
                    let reference = label.reference.split(':').next().unwrap_or_default();
                    if let Ok(id) = reference.parse::<Txid>() {
                        ids.insert(id);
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
            self.include_address_labels(&scripts, &mut ids);
        }
        ids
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

fn descendants(edges: &Relations, root: Txid, removed: &BTreeSet<Txid>) -> BTreeSet<Txid> {
    let mut branch = BTreeSet::new();
    let mut todo = vec![root];
    while let Some(id) = todo.pop() {
        if !removed.contains(&id) && branch.insert(id) {
            if let Some(children) = edges.children.get(&id) {
                todo.extend(children);
            }
        }
    }
    branch
}

fn same_decisions(before: &Resolution, after: &Resolution) -> bool {
    after
        .views
        .summaries
        .iter()
        .all(|(id, summary)| summary.conflicted == before.views.summaries[id].conflicted)
}
