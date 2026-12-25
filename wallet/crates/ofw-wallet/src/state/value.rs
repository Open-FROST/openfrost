//! Exclusions depend on the current input graph and never enter the snapshot.

use std::collections::BTreeSet;

use bitcoin::Txid;

use super::canonical::{heights, Selection};
use super::relations::Relations;
use super::{NonCanonicalReason, TxSummary, Views, WalletState};
use crate::{WalletError, MAX_MONEY};

pub(super) struct Resolution {
    pub views: Views,
    pub selected: Selection,
    pub excluded: BTreeSet<Txid>,
}

impl WalletState {
    pub(super) fn resolve(&self, edges: &Relations) -> Result<Resolution, WalletError> {
        let confirmed = heights(&self.txs, edges)?;
        let choose = |excluded| {
            let selected = Selection::choose(self, edges, &confirmed, &excluded)?;
            let views = self.summarize(edges, &confirmed, &selected);
            Ok(Resolution {
                views,
                selected,
                excluded,
            })
        };
        let first = choose(BTreeSet::new())?;
        let limit = i128::from(MAX_MONEY);
        let confirmed_value = first.total(|tx| tx.confirmations > 0);
        if confirmed_value > limit {
            return Err(WalletError::AmountOutOfRange);
        }
        let total = first.total(|tx| !tx.conflicted);
        if total <= limit {
            return Ok(first);
        }
        let mut second = choose(first.trim_branches(edges, total - limit))?;
        if second.total(|tx| !tx.conflicted) <= limit {
            return Ok(second);
        }
        // A released input can have arbitrarily many oversized alternatives.
        second.reserve_gains(limit - confirmed_value);
        choose(second.excluded)
    }
}

impl Resolution {
    fn total(&self, include: impl Fn(&TxSummary) -> bool) -> i128 {
        self.views
            .summaries
            .values()
            .filter(|tx| include(tx))
            .map(net)
            .sum()
    }

    // Removing a gain can also release a pending debit. Charge the whole
    // branch once, including shared descendants, before choosing the next gain.
    fn trim_branches(self, edges: &Relations, mut excess: i128) -> BTreeSet<Txid> {
        let mut gains = self.gains(|tx| !tx.conflicted);
        let mut removed = BTreeSet::new();
        let mut excluded = BTreeSet::new();
        while let Some((_, root)) = gains.pop() {
            if excess <= 0 {
                break;
            }
            if removed.contains(&root) {
                continue;
            }
            excluded.insert(root);
            let mut todo = vec![root];
            while let Some(id) = todo.pop() {
                let tx = &self.views.summaries[&id];
                if !tx.conflicted && removed.insert(id) {
                    excess -= net(tx);
                    if let Some(children) = edges.children.get(&id) {
                        todo.extend(children);
                    }
                }
            }
        }
        excluded
    }

    // Bound the last pass even if every current winner changes. Reserve only
    // positive gains, without relying on a pending debit surviving selection.
    // Charge every rival of one input although only one can win: the winners are
    // among the charged gains, so their sum cannot pass the limit. The cost is a
    // payment left out of the balance when losing rivals used the room.
    fn reserve_gains(&mut self, mut remaining: i128) {
        let gains = self.gains(|tx| {
            matches!(
                tx.reason,
                None | Some(NonCanonicalReason::Conflict | NonCanonicalReason::Ancestor)
            )
        });
        for (gain, id) in gains {
            if gain <= remaining {
                remaining -= gain;
            } else {
                self.excluded.insert(id);
            }
        }
    }

    fn gains(&self, include: impl Fn(&TxSummary) -> bool) -> Vec<(i128, Txid)> {
        let mut gains: Vec<_> = self
            .views
            .summaries
            .iter()
            .filter(|(_, tx)| !tx.trusted && net(tx) > 0 && include(tx))
            .map(|(&id, tx)| (net(tx), id))
            .collect();
        gains.sort_unstable();
        gains
    }
}

fn net(tx: &TxSummary) -> i128 {
    i128::from(tx.received_sats) - i128::from(tx.spent_sats)
}
