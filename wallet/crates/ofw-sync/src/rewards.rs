//! A coinbase exists only in its block, so nothing pending can depend on one that lost it.

use crate::scan::Round;
use bitcoin::Txid;
use ofw_wallet::{VerifiedTx, WalletState};
use std::collections::{BTreeMap, BTreeSet};

/// Each transaction with whether an active block holds it.
type Known<'a> = BTreeMap<Txid, (&'a VerifiedTx, bool)>;
type Links = BTreeMap<Txid, Vec<Txid>>;

impl Round {
    /// Core can list a spend of a coinbase that only the wallet knows to be disconnected.
    pub(crate) fn conflict_lost_rewards(&mut self, w: &WalletState, common: u64) {
        for id in self.lost_reward_spends(w, common) {
            if let Some(tx) = self.transactions.get_mut(&id) {
                tx.status.conflicted = true;
            }
        }
    }

    fn lost_reward_spends(&self, w: &WalletState, common: u64) -> BTreeSet<Txid> {
        let stored = w.txs().iter().map(|(&id, t)| {
            let anchored = t.anchor().is_some_and(|a| a.height <= common);
            (id, (t.verified(), anchored))
        });
        let listed = self
            .transactions
            .iter()
            .map(|(&id, t)| (id, (&t.verified, t.anchor.is_some())));
        // Core's current reports replace the stored ones.
        let known: Known = stored.chain(listed).collect();
        let (parents, children) = links(&known);
        let anchored = known.iter().filter(|(_, tx)| tx.1).map(|(&id, _)| id);
        // A confirmed spend proves its ancestors, even without their own anchor.
        let confirmed = reach(anchored.collect(), &parents);
        let lost = known
            .iter()
            .filter(|(id, (tx, _))| tx.is_coinbase() && !confirmed.contains(*id))
            .flat_map(|(id, _)| children.get(id).into_iter().flatten().copied());
        reach(lost.collect(), &children)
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
