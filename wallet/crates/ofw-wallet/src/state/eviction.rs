//! Only unprotected pending receipts can make room for other history.

use std::collections::BTreeSet;

use bitcoin::{Address, ScriptBuf, Txid};

use crate::{
    Bip329Type, SyncReport, SyncUpdate, SyncWarning, WalletError, WalletState, MAX_SNAPSHOT_BYTES,
};

impl WalletState {
    pub(super) fn enforce_limits(
        &mut self,
        update: &SyncUpdate,
    ) -> Result<SyncReport, WalletError> {
        let remove = self.evictions(update);
        let count = remove.len();
        if count == 0 {
            self.check_size()?;
            return Ok(SyncReport::default());
        }
        for id in remove {
            self.txs.remove(&id);
        }
        self.filter_relevant();
        self.check_size()?;
        self.rebuild()?;
        Ok(SyncReport {
            warnings: vec![SyncWarning::EvictedUntrusted { count }],
        })
    }

    fn evictions(&self, update: &SyncUpdate) -> Vec<Txid> {
        let mut size = self.snapshot_len();
        let protected = self.protected(update);
        let eligible = self
            .txs
            .keys()
            .filter(|&id| !protected.contains(id))
            .copied();
        let mut pending: usize = eligible
            .clone()
            .map(|id| self.txs[&id].verified.raw_bytes().len())
            .sum();
        let mut remove = Vec::new();
        for id in eligible {
            if pending <= update.max_untrusted_bytes && size <= MAX_SNAPSHOT_BYTES {
                break;
            }
            pending -= self.txs[&id].verified.raw_bytes().len();
            size -= self.txs[&id].snapshot_len();
            remove.push(id);
        }
        remove
    }

    fn protected(&self, update: &SyncUpdate) -> BTreeSet<Txid> {
        let mut keep = self.labeled_transactions();
        for (&id, record) in &self.txs {
            if record.anchor.is_some()
                || record.source_trusted
                || update.broadcast_txids.contains(&id)
                || record
                    .verified
                    .transaction()
                    .input
                    .iter()
                    .any(|i| self.owns(i.previous_output))
            {
                keep.insert(id);
            }
        }
        // Losing the parent would turn a known wallet spend into an unknown input on reload.
        let mut todo: Vec<_> = keep.iter().copied().collect();
        while let Some(id) = todo.pop() {
            if let Some(record) = self.txs.get(&id) {
                for input in &record.verified.transaction().input {
                    let parent = input.previous_output.txid;
                    if self.txs.contains_key(&parent) && keep.insert(parent) {
                        todo.push(parent);
                    }
                }
            }
        }
        keep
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
