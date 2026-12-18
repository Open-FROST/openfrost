//! Bound pending claims without letting them prevent confirmed payments from committing.

use std::collections::{BTreeMap, BTreeSet};

use bitcoin::Txid;

use super::{TxSummary, Views, WalletState};
use crate::{WalletError, MAX_MONEY};

fn net(summary: &TxSummary) -> i128 {
    i128::from(summary.received_sats) - i128::from(summary.spent_sats)
}

impl WalletState {
    /// Summing net flows counts each unspent coin once. Wide signed totals also cover
    /// batches of unbacked claims that could overflow a u64 before the limit check.
    pub(super) fn excess_value(&self, views: &Views) -> Result<BTreeSet<Txid>, WalletError> {
        let limit = i128::from(MAX_MONEY);
        let active = views.summaries.values().filter(|s| !s.conflicted);
        let confirmed: i128 = active
            .clone()
            .filter(|s| s.confirmations > 0)
            .map(net)
            .sum();
        if confirmed > limit {
            return Err(WalletError::AmountOutOfRange);
        }
        let total: i128 = active.map(net).sum();
        Ok(self.quarantine(views, total - limit))
    }

    /// Prefer smaller receipts. Exclude the largest unsupported gain and its live
    /// descendants first. A suspect child must not invalidate its parents.
    fn quarantine(&self, views: &Views, mut over: i128) -> BTreeSet<Txid> {
        let mut excluded = BTreeSet::new();
        if over <= 0 {
            return excluded;
        }
        let mut gains = BTreeSet::new();
        let mut children = BTreeMap::<Txid, Vec<Txid>>::new();
        for (&id, summary) in &views.summaries {
            if summary.trusted || summary.conflicted {
                continue;
            }
            if net(summary) > 0 {
                gains.insert((net(summary), id));
            }
            for input in &self.txs[&id].verified.transaction().input {
                children
                    .entry(input.previous_output.txid)
                    .or_default()
                    .push(id);
            }
        }
        for (_, id) in gains.into_iter().rev() {
            if over <= 0 {
                break;
            }
            over -= exclude_branch(id, views, &mut children, &mut excluded);
        }
        excluded
    }
}

fn exclude_branch(
    id: Txid,
    views: &Views,
    children: &mut BTreeMap<Txid, Vec<Txid>>,
    excluded: &mut BTreeSet<Txid>,
) -> i128 {
    let mut removed = 0;
    let mut todo = vec![id];
    while let Some(next) = todo.pop() {
        if excluded.insert(next) {
            removed += net(&views.summaries[&next]);
            if let Some(spends) = children.remove(&next) {
                todo.extend(spends);
            }
        }
    }
    removed
}
