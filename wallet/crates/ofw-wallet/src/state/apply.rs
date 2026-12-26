//! Every fallible step operates on a private candidate.

use std::collections::BTreeSet;

use crate::{
    AnchorProvenance, HeaderChain, LabelStore, StoredTx, SyncReport, SyncUpdate, TxAnchor,
    WalletError, WalletState,
};

impl WalletState {
    /// Replaces labels and freeze flags only if the complete wallet still fits.
    pub fn replace_labels(&mut self, labels: LabelStore) -> Result<(), WalletError> {
        if labels.network() != self.network() {
            return Err(WalletError::WrongNetwork);
        }
        let mut next = self.clone();
        next.labels = labels;
        next.check_size()?;
        next.rebuild()?;
        *self = next;
        Ok(())
    }

    /// Commits one complete batch from a trusted adapter.
    ///
    /// The caller checks backend claims and proofs before building the batch. This method
    /// checks consistency with the committed wallet. An error leaves the wallet unchanged.
    pub fn apply_sync_update(&mut self, update: SyncUpdate) -> Result<SyncReport, WalletError> {
        let (next, report) = self.prepare_update(update)?;
        *self = next;
        Ok(report)
    }

    pub(crate) fn prepare_update(
        &self,
        mut update: SyncUpdate,
    ) -> Result<(Self, SyncReport), WalletError> {
        let spv = update.headers.is_some();
        if spv && update.txs.iter().any(StoredTx::source_trusted) {
            return Err(WalletError::UntrustedSource);
        }
        let mut next = self.clone();
        next.stage_chain(&update)?;
        next.tip = update.tip;
        next.merge(std::mem::take(&mut update.txs), spv)?;
        if let Some(chain) = update.headers.take() {
            next.headers = chain;
        }
        next.check_batch(self)?;
        if spv {
            // A rescan never leaves the checkpoint lower than it was.
            let floor = self.headers.checkpoint().height();
            next.headers.compact(update.max_reorg_depth, floor)?;
        } else {
            next.headers = HeaderChain::new(next.headers.checkpoint());
        }
        let report = next.enforce_limits(&update)?;
        Ok((next, report))
    }

    fn check_tip_height(&self, height: u64) -> Result<(), WalletError> {
        if height < self.headers.checkpoint().height() {
            return Err(WalletError::ReorgBelowCheckpoint);
        }
        if height == u64::MAX {
            return Err(WalletError::InvalidHeader);
        }
        Ok(())
    }

    fn stage_chain(&mut self, update: &SyncUpdate) -> Result<(), WalletError> {
        if let Some(chain) = update.headers.as_ref().filter(|_| update.rescan) {
            return self.stage_rescan(chain);
        }
        let (height, hash) = update.tip;
        self.check_tip_height(height)?;
        if let Some(common) = update.core_fork {
            return self.stage_core_fork(update, common);
        }
        if let Some(chain) = &update.headers {
            let fork = chain.fork_from(&self.headers)?;
            if self.tip == self.headers.tip() {
                if let Some(common) = fork {
                    if self.tip.0 - common > update.max_reorg_depth {
                        return Err(WalletError::BrokenHeaderChain);
                    }
                    self.clear_disconnected(common);
                }
                return Ok(());
            }
            if chain.hash_at(self.tip.0) != Some(self.tip.1) {
                return Err(WalletError::InsufficientChainWork);
            }
        }
        if height < self.tip.0 || (height == self.tip.0 && hash != self.tip.1) {
            return Err(WalletError::InsufficientChainWork);
        }
        Ok(())
    }

    pub(super) fn clear_disconnected(&mut self, common: u64) {
        self.disconnect_where(|a| a.height > common);
    }

    pub(super) fn disconnect_where(&mut self, lost: impl Fn(TxAnchor) -> bool) {
        for entry in self.txs.values_mut() {
            if entry.anchor.is_some_and(&lost) {
                entry.disconnect();
            }
        }
    }

    fn merge(&mut self, changes: Vec<StoredTx>, spv: bool) -> Result<(), WalletError> {
        let mut seen = BTreeSet::new();
        for mut record in changes {
            let id = record.verified.txid();
            if !seen.insert(id) {
                return Err(WalletError::InvalidTransaction);
            }
            let previous = self.txs.get(&id);
            record.disproved = record.anchor.is_none()
                && (record.disproved || previous.is_some_and(StoredTx::disproved));
            let old = previous.and_then(|t| t.anchor);
            if let Some(anchor) = old {
                preserve_anchor(anchor, &mut record, self.headers.checkpoint().height())?;
            }
            if let Some(prev) = previous.filter(|_| old.is_some() || record.anchor.is_none()) {
                // Keep stored bytes until an anchor arrives, and keep the first anchored witness.
                record.verified = prev.verified.clone();
            }
            if let Some(anchor) = record.anchor {
                let proof = matches!(anchor.provenance, AnchorProvenance::SpvVerified { .. });
                if old != Some(anchor)
                    && (proof != spv || (spv && anchor.height < self.headers.checkpoint().height()))
                {
                    return Err(WalletError::InvalidTransaction);
                }
            }
            self.txs.insert(id, record);
        }
        Ok(())
    }
}

fn preserve_anchor(
    old: TxAnchor,
    record: &mut StoredTx,
    checkpoint: u64,
) -> Result<(), WalletError> {
    let same = record
        .anchor
        .is_some_and(|a| a.height == old.height && a.block_hash == old.block_hash);
    if !same {
        return Err(if old.height <= checkpoint {
            WalletError::ReorgBelowCheckpoint
        } else {
            WalletError::InvalidTransaction
        });
    }
    if let AnchorProvenance::SpvVerified { .. } = old.provenance {
        if record
            .anchor
            .is_some_and(|a| a.provenance != AnchorProvenance::CoreConfirmed && a != old)
        {
            return Err(WalletError::InvalidTransaction);
        }
        record.anchor = Some(old);
    }
    Ok(())
}
