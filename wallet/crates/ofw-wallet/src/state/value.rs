//! Recompute canonical membership after each exclusion. Exclusions never enter the snapshot.

use std::collections::BTreeSet;

use bitcoin::Txid;

use super::canonical::{heights, Selection};
use super::relations::Relations;
use super::{TxSummary, Views, WalletState};
use crate::{WalletError, MAX_MONEY};

pub(super) struct Resolution {
    pub views: Views,
    pub selected: Selection,
    pub excluded: BTreeSet<Txid>,
}

impl WalletState {
    pub(super) fn resolve(&self) -> Result<Resolution, WalletError> {
        let edges = Relations::new(&self.txs)?;
        let confirmed = heights(&self.txs, &edges)?;
        let mut excluded = BTreeSet::new();
        loop {
            let selected = Selection::choose(&self.txs, &edges, &confirmed, &excluded)?;
            let views = self.summarize(&edges, &confirmed, &selected);
            let Some(next) = excess(&views)? else {
                return Ok(Resolution {
                    views,
                    selected,
                    excluded,
                });
            };
            // Only a canonical record can be chosen, so this set grows on each pass.
            excluded.insert(next);
        }
    }
}

fn net(tx: &TxSummary) -> i128 {
    i128::from(tx.received_sats) - i128::from(tx.spent_sats)
}

fn excess(views: &Views) -> Result<Option<Txid>, WalletError> {
    let limit = i128::from(MAX_MONEY);
    let active = views.summaries.iter().filter(|(_, tx)| !tx.conflicted);
    let confirmed: i128 = active
        .clone()
        .filter(|(_, tx)| tx.confirmations > 0)
        .map(|(_, tx)| net(tx))
        .sum();
    if confirmed > limit {
        return Err(WalletError::AmountOutOfRange);
    }
    if active.clone().map(|(_, tx)| net(tx)).sum::<i128>() <= limit {
        return Ok(None);
    }
    active
        .filter(|(_, tx)| !tx.trusted && net(tx) > 0)
        .map(|(&id, tx)| (net(tx), id))
        .max()
        .map(|(_, id)| Some(id))
        .ok_or(WalletError::AmountOutOfRange)
}
