//! Eviction removes evidence. Rebuild decisions from the surviving reports.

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
    preferred: BTreeSet<Txid>,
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
        for id in candidates {
            if budget.fits(update) {
                break;
            }
            self.remove_branch(id, edges, &protection.keep, &mut budget);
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
        let mut excluded = Vec::new();
        let mut other = Vec::new();
        let mut preferred = Vec::new();
        for (&id, tx) in &self.txs {
            if !protection.keep.contains(&id) {
                budget.raw += tx.verified.raw_bytes().len();
                if before.excluded.contains(&id) {
                    excluded.push(id);
                } else if protection.preferred.contains(&id) {
                    preferred.push(id);
                } else {
                    other.push(id);
                }
            }
        }
        excluded.into_iter().chain(other).chain(preferred)
    }

    fn remove_branch(
        &mut self,
        root: Txid,
        edges: &Relations,
        keep: &BTreeSet<Txid>,
        budget: &mut Budget,
    ) {
        let mut todo = vec![root];
        while let Some(id) = todo.pop() {
            // A pinned transaction can outlive unverified foreign funding.
            if keep.contains(&id) {
                continue;
            }
            if let Some(tx) = self.txs.remove(&id) {
                budget.raw -= tx.verified.raw_bytes().len();
                budget.encoded -= tx.snapshot_len();
                if let Some(children) = edges.children.get(&id) {
                    todo.extend(children);
                }
            }
        }
    }

    fn protected(&self, update: &SyncUpdate, views: &Views) -> Protection {
        let mut protection = self.labeled_transactions();
        for (&id, record) in &self.txs {
            let summary = &views.summaries[&id];
            // A server can invent both halves of a receipt and spend pair.
            // Require trusted wallet funding for every input of a live spend.
            let live_spend = !summary.conflicted
                && inputs(record).all(|op| self.owns(op) && views.summaries[&op.txid].trusted);
            if summary.trusted || update.broadcast_txids.contains(&id) || live_spend {
                protection.keep.insert(id);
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
            self.include_address_labels(&scripts, &mut protection.preferred);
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
