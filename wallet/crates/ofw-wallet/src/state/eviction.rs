//! Only unprotected pending receipts can make room for other history.

use std::collections::BTreeSet;

use bitcoin::{Address, ScriptBuf, Txid};

use super::Views;
use crate::{
    Bip329Type, SyncReport, SyncUpdate, SyncWarning, WalletError, WalletState, MAX_SNAPSHOT_BYTES,
};

impl WalletState {
    pub(super) fn enforce_limits(
        &mut self,
        update: &SyncUpdate,
    ) -> Result<SyncReport, WalletError> {
        let (mut views, mut spent) = self.resolve()?;
        let mut count = self.evict(update, &views);
        if count > 0 {
            (views, spent) = self.resolve()?;
        }
        let excess = self.excess_value(&views)?;
        if !excess.is_empty() {
            self.retain_conflicts(&excess, &views);
            for id in excess {
                self.txs.get_mut(&id).expect("pending claim").disconnect();
            }
            self.filter_relevant();
            let (revised, _) = self.resolve()?;
            count += self.evict(update, &revised);
            (views, spent) = self.resolve()?;
        }
        self.check_size()?;
        self.finish(views, &spent)?;
        let mut report = SyncReport::default();
        if count > 0 {
            report
                .warnings
                .push(SyncWarning::EvictedUntrusted { count });
        }
        Ok(report)
    }

    fn evict(&mut self, update: &SyncUpdate, views: &Views) -> usize {
        let remove = self.evictions(update, views);
        if !remove.is_empty() {
            self.retain_conflicts(&remove, views);
            self.txs.retain(|id, _| !remove.contains(id));
            self.filter_relevant();
        }
        remove.len()
    }

    /// Persist a losing decision if we are about to lose its parent or winning rival.
    fn retain_conflicts(&mut self, removed: &BTreeSet<Txid>, views: &Views) {
        let released: BTreeSet<_> = removed
            .iter()
            .filter(|&id| !views.summaries[id].conflicted)
            .flat_map(|id| &self.txs[id].verified.transaction().input)
            .map(|i| i.previous_output)
            .collect();
        for (id, record) in &mut self.txs {
            if !views.summaries[id].conflicted || removed.contains(id) {
                continue;
            }
            if record.verified.transaction().input.iter().any(|i| {
                removed.contains(&i.previous_output.txid) || released.contains(&i.previous_output)
            }) {
                record.disconnect();
            }
        }
    }

    fn evictions(&self, update: &SyncUpdate, views: &Views) -> BTreeSet<Txid> {
        let mut size = self.snapshot_len();
        let protected = self.protected(update, views);
        let eligible = self
            .txs
            .keys()
            .filter(|&id| !protected.contains(id))
            .copied();
        let mut pending: usize = eligible
            .clone()
            .map(|id| self.txs[&id].verified.raw_bytes().len())
            .sum();
        let mut remove = BTreeSet::new();
        for id in eligible {
            if pending <= update.max_untrusted_bytes && size <= MAX_SNAPSHOT_BYTES {
                break;
            }
            pending -= self.txs[&id].verified.raw_bytes().len();
            size -= self.txs[&id].snapshot_len();
            remove.insert(id);
        }
        remove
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
        self.keep_funding(&mut keep, views);
        keep
    }

    fn keep_funding(&self, keep: &mut BTreeSet<Txid>, views: &Views) {
        // Losing the parent would turn a known wallet spend into an unknown input on reload.
        let mut todo: Vec<_> = keep.iter().copied().collect();
        while let Some(id) = todo.pop() {
            let Some(summary) = views.summaries.get(&id) else {
                continue;
            };
            // A protected outgoing transaction with no change needs its funding
            // record even when conflicted. Otherwise it disappears from wallet history.
            if summary.conflicted && self.pays_wallet(&self.txs[&id]) {
                continue;
            }
            if let Some(record) = self.txs.get(&id) {
                for input in &record.verified.transaction().input {
                    let parent = input.previous_output.txid;
                    if self.txs.contains_key(&parent) && keep.insert(parent) {
                        todo.push(parent);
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
