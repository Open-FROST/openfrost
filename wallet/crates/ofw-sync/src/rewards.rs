//! A coinbase exists only in its block, so nothing pending can depend on one that lost it.
//! A spend that is new to the wallet can't enter before its coinbase matures either.

use crate::scan::Round;
use bitcoin::Txid;
use ofw_wallet::{VerifiedTx, WalletState, COINBASE_MATURITY};
use std::collections::{BTreeMap, BTreeSet};

/// Each transaction with the height of the active block that holds it.
type Known<'a> = BTreeMap<Txid, (&'a VerifiedTx, Option<u64>)>;
type Links = BTreeMap<Txid, Vec<Txid>>;

impl Round {
    /// Core can list a spend of a coinbase that a fork disconnected or made immature again.
    pub(crate) fn conflict_reward_spends(&mut self, w: &WalletState, common: u64) {
        for id in self.blocked_reward_spends(w, common) {
            if let Some(tx) = self.transactions.get_mut(&id) {
                tx.status.conflicted = true;
            }
        }
    }

    fn blocked_reward_spends(&self, w: &WalletState, common: u64) -> BTreeSet<Txid> {
        let known = self.known(w, common);
        let (parents, children) = links(&known);
        let anchored = known.iter().filter(|(_, tx)| tx.1.is_some());
        // A confirmed spend proves its ancestors, even without their own anchor.
        let confirmed = reach(anchored.map(|(&id, _)| id).collect(), &parents);
        let mut blocked = Vec::new();
        for (id, (_, height)) in known.iter().filter(|(_, tx)| tx.0.is_coinbase()) {
            let lost = !confirmed.contains(id);
            let immature =
                height.is_some_and(|h| (self.tip.0 + 1).saturating_sub(h) < COINBASE_MATURITY);
            // The wallet itself holds back a spend that it already stores.
            let spends = children.get(id).into_iter().flatten().copied();
            blocked.extend(spends.filter(|id| lost || immature && !w.txs().contains_key(id)));
        }
        reach(blocked, &children)
    }

    /// Core's current reports replace the stored ones.
    fn known<'a>(&'a self, w: &'a WalletState, common: u64) -> Known<'a> {
        let stored = w.txs().iter().map(|(&id, t)| {
            let height = t.anchor().map(|a| a.height).filter(|&h| h <= common);
            (id, (t.verified(), height))
        });
        let listed = self
            .transactions
            .iter()
            .map(|(&id, t)| (id, (&t.verified, t.anchor.map(|a| a.0))));
        stored.chain(listed).collect()
    }
}

fn links(known: &Known) -> (Links, Links) {
    let (mut parents, mut children) = (Links::new(), Links::new());
    for (&id, (tx, _)) in known {
        for input in &tx.transaction().input {
            let parent = input.previous_output.txid;
            if known.contains_key(&parent) {
                parents.entry(id).or_default().push(parent);
                children.entry(parent).or_default().push(id);
            }
        }
    }
    (parents, children)
}

fn reach(mut todo: Vec<Txid>, next: &Links) -> BTreeSet<Txid> {
    let mut seen = BTreeSet::new();
    while let Some(id) = todo.pop() {
        if seen.insert(id) {
            todo.extend(next.get(&id).into_iter().flatten());
        }
    }
    seen
}
