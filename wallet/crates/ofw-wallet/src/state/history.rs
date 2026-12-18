//! Resolve parents before their children. Confirmed transactions claim inputs first.

use std::collections::{BTreeMap, BTreeSet};

use bitcoin::{OutPoint, Txid};

use super::{Balance, TxSummary, Views, WalletState, WalletUtxo};
use crate::{WalletError, COINBASE_MATURITY, MAX_MONEY};

#[derive(Default)]
struct Order {
    children: BTreeMap<Txid, Vec<Txid>>,
    waiting: BTreeMap<Txid, usize>,
    ready: BTreeSet<(bool, bool, bool, Txid)>,
}

impl Order {
    fn new(wallet: &WalletState) -> Self {
        let mut order = Self::default();
        for (&id, record) in &wallet.txs {
            let mut waiting = 0;
            for input in &record.verified.transaction().input {
                let parent = input.previous_output.txid;
                if wallet.txs.contains_key(&parent) {
                    order.children.entry(parent).or_default().push(id);
                    waiting += 1;
                }
            }
            if waiting == 0 {
                order.queue(wallet, id);
            } else {
                order.waiting.insert(id, waiting);
            }
        }
        order
    }

    fn queue(&mut self, wallet: &WalletState, id: Txid) {
        let record = &wallet.txs[&id];
        self.ready.insert((
            record.anchor.is_some(),
            record.active_mempool,
            record.source_trusted,
            id,
        ));
    }

    fn next(&mut self, wallet: &WalletState) -> Option<Txid> {
        let (_, _, _, id) = self.ready.pop_last()?;
        for child in self.children.remove(&id).unwrap_or_default() {
            let count = self
                .waiting
                .get_mut(&child)
                .expect("each edge has a waiting child");
            *count -= 1;
            if *count == 0 {
                self.queue(wallet, child);
            }
        }
        Some(id)
    }
}

impl WalletState {
    pub(super) fn rebuild(&mut self) -> Result<(), WalletError> {
        let mut views = Views::default();
        let mut spent = BTreeSet::new();
        let mut order = Order::new(self);
        while let Some(id) = order.next(self) {
            let summary = self.summarize(id, &views, &mut spent)?;
            views.summaries.insert(id, summary);
        }
        if views.summaries.len() != self.txs.len() {
            return Err(WalletError::InvalidTransaction);
        }
        self.collect_coins(&mut views, &spent)?;
        self.views = views;
        Ok(())
    }

    fn collect_coins(
        &self,
        views: &mut Views,
        spent: &BTreeSet<OutPoint>,
    ) -> Result<(), WalletError> {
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
                if !spent.contains(&op)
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

    fn summarize(
        &self,
        id: Txid,
        views: &Views,
        spent: &mut BTreeSet<OutPoint>,
    ) -> Result<TxSummary, WalletError> {
        let record = &self.txs[&id];
        let tx = record.verified.transaction();
        let mut s = TxSummary {
            confirmations: record.anchor.map_or(0, |a| self.tip.0 - a.height + 1),
            conflicted: record.server_conflicted,
            trusted: record.source_trusted && record.active_mempool,
            ..TxSummary::default()
        };
        for input in &tx.input {
            self.account_input(&mut s, input.previous_output, views, spent);
        }
        if record.anchor.is_some() && s.conflicted {
            return Err(WalletError::InvalidTransaction);
        }
        if !s.conflicted && !tx.is_coinbase() {
            spent.extend(tx.input.iter().map(|i| i.previous_output));
        }
        s.trusted = !s.conflicted && (record.anchor.is_some() || s.trusted);
        s.received_sats = self.received_sats(id);
        Ok(s)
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

    fn account_input(
        &self,
        summary: &mut TxSummary,
        op: OutPoint,
        views: &Views,
        spent: &BTreeSet<OutPoint>,
    ) {
        let parent = views.summaries.get(&op.txid);
        summary.conflicted |= spent.contains(&op) || parent.is_some_and(|p| p.conflicted);
        let owned = self
            .output(op)
            .filter(|o| self.derivation.locate_script(&o.script_pubkey).is_some());
        summary.trusted &= owned.is_some() && parent.is_some_and(|p| p.trusted);
        if let Some(out) = owned {
            summary.spent_sats += out.value.to_sat();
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
