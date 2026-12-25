//! Reduce current observations to wallet records without filtering foreign evidence.

use crate::{
    convert, inconsistent,
    scan::{Observed, Round},
    Calls, CoreBackend, CoreSession, SyncError,
};
use bitcoin::{OutPoint, Txid};
use ofw_core_rpc::{TxCategory, WalletTxEntry, WalletTxRaw};
use ofw_wallet::{StoredTx, SyncUpdate, WalletState};
use std::collections::BTreeSet;

pub(crate) struct Status {
    trusted: bool,
    conflicted: bool,
    rivals: Vec<Txid>,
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
        let mut rivals = Vec::new();
        let ids = raw
            .wallet_conflicts
            .iter()
            .chain(entries.iter().flat_map(|e| &e.wallet_conflicts));
        for &id in ids {
            *remaining = remaining.checked_sub(1).ok_or(SyncError::SyncIncomplete)?;
            rivals.push(convert::id(id));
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

impl Observed {
    fn conflicts(&self, unspent: &BTreeSet<OutPoint>) -> bool {
        self.status.conflicted
            || self
                .verified
                .transaction()
                .input
                .iter()
                .any(|i| unspent.contains(&i.previous_output))
    }

    fn record(self, unspent: &BTreeSet<OutPoint>, winners: &BTreeSet<Txid>) -> StoredTx {
        if let Some((height, hash)) = self.anchor {
            return StoredTx::core_confirmed(self.verified, height, hash);
        }
        let active = winners.contains(&self.verified.txid());
        if self.conflicts(unspent)
            || (!active && self.status.rivals.iter().any(|id| winners.contains(id)))
        {
            return StoredTx::conflicted(self.verified);
        }
        StoredTx::pending(self.verified, active, self.status.trusted)
    }
}

impl Round {
    fn winners(&self) -> BTreeSet<Txid> {
        let funding: BTreeSet<_> = self.unspent.iter().map(|op| op.txid).collect();
        self.transactions
            .iter()
            .filter_map(|(&id, t)| {
                let live = t.status.trusted || funding.contains(&id);
                (t.anchor.is_some() || (live && !t.conflicts(&self.unspent))).then_some(id)
            })
            .collect()
    }

    pub(crate) fn classify(self, w: &WalletState) -> Result<SyncUpdate, SyncError> {
        let winners = self.winners();
        let mut changes = Vec::new();
        for (id, old) in w.txs() {
            if self.transactions.contains_key(id) {
                continue;
            }
            if old.anchor().is_none() && !old.server_conflicted() {
                changes.push(StoredTx::conflicted(old.verified().clone()));
            }
        }
        for tx in self.transactions.into_values() {
            changes.push(tx.record(&self.unspent, &winners));
        }
        Ok(SyncUpdate::core(self.tip, changes))
    }
}

impl<B: CoreBackend> Calls<'_, B> {
    pub(crate) fn check_missing(
        &mut self,
        s: &CoreSession,
        w: &WalletState,
        round: &Round,
    ) -> Result<(), SyncError> {
        let floor = s.floor(w);
        let mut checked = BTreeSet::new();
        for (id, old) in w.txs() {
            let Some(anchor) = old.anchor() else { continue };
            if round.transactions.contains_key(id) {
                continue;
            }
            if anchor.height >= floor {
                return Err(inconsistent());
            }
            // Omission before the scan floor says nothing about the active chain.
            if checked.insert(anchor.height) {
                let active = self.call(|b| b.get_block_hash(anchor.height))?;
                if convert::hash(active) != anchor.block_hash {
                    return Err(if anchor.height <= w.header_chain().checkpoint().height() {
                        SyncError::ReorgBelowCheckpoint
                    } else {
                        SyncError::InsufficientChainWork
                    });
                }
            }
        }
        Ok(())
    }
}

impl CoreSession {
    fn floor(&self, w: &WalletState) -> u64 {
        w.birthday_height()
            .max(self.pruned_horizon.unwrap_or_default())
    }
}
