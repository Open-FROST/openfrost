//! Derive trust in parent order after canonical membership is fixed.

use bitcoin::{OutPoint, Txid};

use super::canonical::{Heights, Selection};
use super::relations::Relations;
use super::value::Resolution;
use super::{Balance, TxSummary, Views, WalletState, WalletUtxo};
use crate::{WalletError, COINBASE_MATURITY, MAX_MONEY};

impl WalletState {
    pub(super) fn rebuild(&mut self) -> Result<(), WalletError> {
        let edges = Relations::new(&self.txs)?;
        self.finish(self.resolve(&edges)?)
    }

    pub(super) fn summarize(
        &self,
        edges: &Relations,
        confirmed: &Heights,
        selected: &Selection,
    ) -> Views {
        let mut views = Views::default();
        for &id in &edges.parents_first {
            let record = &self.txs[&id];
            let reason = selected.reasons[&id];
            let mut summary = TxSummary {
                confirmations: confirmed.get(&id).map_or(0, |h| self.tip.0 - h + 1),
                conflicted: reason.is_some(),
                reason,
                trusted: record.source_trusted && record.active_mempool,
                received_sats: self.received_sats(id),
                spent_sats: 0,
            };
            for input in &record.verified.transaction().input {
                self.account_input(&mut summary, input.previous_output, &views);
            }
            summary.trusted = !summary.conflicted && (summary.confirmations > 0 || summary.trusted);
            views.summaries.insert(id, summary);
        }
        views
    }

    pub(super) fn finish(&mut self, resolved: Resolution) -> Result<(), WalletError> {
        let mut views = resolved.views;
        self.collect_coins(&mut views, &resolved.selected)?;
        views.summaries.retain(|id, _| self.relevant(&self.txs[id]));
        self.views = views;
        Ok(())
    }

    fn collect_coins(&self, views: &mut Views, selected: &Selection) -> Result<(), WalletError> {
        for (&id, summary) in &views.summaries {
            if summary.conflicted {
                continue;
            }
            for (n, out) in self.txs[&id]
                .verified
                .transaction()
                .output
                .iter()
                .enumerate()
            {
                let op = OutPoint::new(id, n as u32);
                if !selected.claims.contains(&op)
                    && self.derivation.locate_script(&out.script_pubkey).is_some()
                {
                    let coin = self.coin(op, out.value.to_sat(), summary);
                    views.balance.add(coin)?;
                    views.utxos.insert(op, coin);
                }
            }
        }
        Ok(())
    }

    fn received_sats(&self, id: Txid) -> u64 {
        self.txs[&id]
            .verified
            .transaction()
            .output
            .iter()
            .filter(|o| self.derivation.locate_script(&o.script_pubkey).is_some())
            .map(|o| o.value.to_sat())
            .sum()
    }

    fn account_input(&self, summary: &mut TxSummary, op: OutPoint, views: &Views) {
        let parent = views.summaries.get(&op.txid);
        let owned = self
            .output(op)
            .filter(|o| self.derivation.locate_script(&o.script_pubkey).is_some());
        summary.trusted &= owned.is_some() && parent.is_some_and(|p| p.trusted);
        if let Some(out) = owned {
            // Disproved history can include inconsistent input sums.
            summary.spent_sats = summary.spent_sats.saturating_add(out.value.to_sat());
        }
    }

    fn coin(&self, op: OutPoint, value_sats: u64, summary: &TxSummary) -> WalletUtxo {
        WalletUtxo {
            value_sats,
            confirmations: summary.confirmations,
            is_coinbase: self.txs[&op.txid].verified.is_coinbase(),
            frozen: self.labels.is_output_frozen(op),
            trusted: summary.trusted,
        }
    }
}

impl Balance {
    fn add(&mut self, coin: WalletUtxo) -> Result<(), WalletError> {
        let immature = coin.is_coinbase && coin.confirmations < COINBASE_MATURITY;
        let category = if immature {
            &mut self.immature_sats
        } else if coin.confirmations > 0 {
            &mut self.confirmed_sats
        } else if coin.trusted {
            &mut self.trusted_pending_sats
        } else {
            &mut self.untrusted_pending_sats
        };
        *category += coin.value_sats;
        if coin.frozen {
            self.frozen_sats += coin.value_sats;
        } else if coin.trusted && !immature {
            self.spendable_sats += coin.value_sats;
        }
        let total = self.confirmed_sats
            + self.immature_sats
            + self.trusted_pending_sats
            + self.untrusted_pending_sats;
        if total > MAX_MONEY {
            return Err(WalletError::AmountOutOfRange);
        }
        Ok(())
    }
}
