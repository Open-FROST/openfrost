use std::collections::BTreeMap;

use bitcoin::Txid;

use super::property_tests::SplitMix64;
use crate::sync::fixtures::*;
use crate::*;

const STEPS: u32 = 24;
const SEEDS: u8 = 8;

struct Replay {
    state: WalletState,
    reports: BTreeMap<Txid, StoredTx>,
}

impl Replay {
    fn fork(&mut self, update: SyncUpdate) {
        // Every simulated fork replaces the entire suffix after genesis.
        for tx in self.reports.values_mut() {
            if tx.anchor().is_some() {
                *tx = StoredTx::conflicted(tx.verified().clone());
            }
        }
        for tx in &update.txs {
            self.reports.insert(tx.verified().txid(), tx.clone());
        }
        let headers = update.headers.clone().unwrap();
        self.state.apply_sync_update(update).unwrap();
        self.reports
            .retain(|id, _| self.state.txs().contains_key(id));
        let mut expected = wallet();
        let txs = self.reports.values().cloned().collect();
        expected
            .apply_sync_update(SyncUpdate::headers(headers, 0, txs))
            .unwrap();
        // Simply loading the live snapshot would repeat any invented status.
        let fresh = roundtrip(&expected);
        assert_eq!(self.state.txs(), fresh.txs());
        assert_eq!(self.state.transactions(), fresh.transactions());
        assert_eq!(self.state.balance(), fresh.balance());
        self.state = roundtrip(&self.state);
    }
}

#[test]
fn forks_and_removals_agree_with_replaying_the_retained_reports() {
    for seed in 1..=SEEDS {
        let mut run = Replay {
            state: wallet(),
            reports: BTreeMap::new(),
        };
        let parent = received(seed);
        let child = payment(&[first(&parent)], 90, own(), 0);
        let rival = payment(&[prev(seed)], 80, own(), 0);
        let mut rng = SplitMix64(u64::from(seed));
        for step in 1..=STEPS {
            let height = u64::from(step);
            let headers = chain(height, step);
            let mut batch = vec![pending(rival.clone())];
            match rng.pick(4) {
                0 => batch.push(StoredTx::conflicted(parent.clone())),
                1 => batch.push(proved(child.clone(), &headers, height)),
                2 => batch.push(StoredTx::pending(parent.clone(), true, false)),
                _ => batch.push(pending(child.clone())),
            }
            let mut update = SyncUpdate::headers(headers, height, batch);
            if rng.pick(2) == 0 {
                update.max_untrusted_bytes = 0;
            }
            update.broadcast_txids.insert(rival.txid());
            run.fork(update);
        }
    }
}
