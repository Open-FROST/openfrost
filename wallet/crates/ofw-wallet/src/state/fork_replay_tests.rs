//! Compare a wallet that lives through Core forks with one that only sees the final reports.

use std::collections::BTreeMap;

use bitcoin::hashes::Hash;
use bitcoin::{BlockHash, Txid};

use super::property_tests::SplitMix64;
use crate::sync::fixtures::*;
use crate::*;

const STEPS: u8 = 32;
const SEEDS: u64 = 32;
const TALLEST: u64 = 8;

#[derive(Clone)]
struct Node {
    // The active chain by height.
    blocks: Vec<BlockHash>,
    reports: BTreeMap<Txid, StoredTx>,
}

impl Node {
    fn tip(&self) -> (u64, BlockHash) {
        let height = self.blocks.len() - 1;
        (height as u64, self.blocks[height])
    }

    /// Replaces every block above a random height with blocks that no other step mines.
    fn fork(&mut self, rng: &mut SplitMix64, step: u8) -> u64 {
        let common = rng.pick(self.blocks.len()) as u64;
        let tip = common + rng.pick((TALLEST - common + 1) as usize) as u64;
        self.blocks.truncate(common as usize + 1);
        for height in common + 1..=tip {
            let mut bytes = [step; 32];
            bytes[0] = height as u8;
            self.blocks.push(BlockHash::from_byte_array(bytes));
        }
        for tx in self.reports.values_mut() {
            if tx.anchor().is_some_and(|a| a.height > common) {
                *tx = StoredTx::conflicted(tx.verified().clone());
            }
        }
        common
    }

    /// Reports one transaction, unless a shared block already confirms it.
    fn report(&mut self, rng: &mut SplitMix64, txs: &[VerifiedTx], common: u64) -> Vec<StoredTx> {
        let tx = txs[rng.pick(txs.len())].clone();
        let id = tx.txid();
        let old = self.reports.get(&id);
        if old.is_some_and(|t| t.anchor().is_some()) {
            return Vec::new();
        }
        let (height, hash) = self.tip();
        let entry = match rng.pick(4) {
            0 => StoredTx::conflicted(tx),
            1 => pending(tx),
            _ if height > common => StoredTx::core_confirmed(tx, height, hash),
            _ => StoredTx::pending(tx, true, true),
        };
        self.reports.insert(id, entry.clone());
        vec![entry]
    }

    fn fresh(&self) -> Result<WalletState, WalletError> {
        let mut state = wallet();
        let txs = self.reports.values().cloned().collect();
        state.apply_sync_update(SyncUpdate::core(self.tip(), txs))?;
        Ok(state)
    }
}

#[test]
fn core_forks_agree_with_a_wallet_that_only_saw_the_result() {
    let parent = received(1);
    let child = payment(&[first(&parent)], 90, own(), 0);
    let grandchild = payment(&[first(&child)], 70, own(), 0);
    let rival = payment(&[prev(1)], 80, own(), 0);
    let txs = [parent, child, grandchild, rival];
    let (mut accepted, mut refused) = (0, 0);
    for seed in 1..=SEEDS {
        let mut rng = SplitMix64(seed);
        let mut state = wallet();
        let mut node = Node {
            blocks: vec![state.tip().1],
            reports: BTreeMap::new(),
        };
        for step in 1..=STEPS {
            let mut next = node.clone();
            let common = next.fork(&mut rng, step);
            let batch = next.report(&mut rng, &txs, common);
            let update = SyncUpdate::core_reorg(next.tip(), common, batch);
            if check(&mut state, update, next.fresh()) {
                node = next;
                accepted += 1;
            } else {
                refused += 1;
            }
        }
    }
    // Rival confirmations make some batches impossible. Both outcomes need coverage.
    assert!(accepted > refused && refused > 0, "{accepted} {refused}");
}

fn check(
    state: &mut WalletState,
    update: SyncUpdate,
    fresh: Result<WalletState, WalletError>,
) -> bool {
    let before = state.to_snapshot_bytes();
    let live = state.apply_sync_update(update);
    match fresh {
        Ok(expected) => {
            live.unwrap();
            *state = roundtrip(state);
            assert_eq!(state.to_snapshot_bytes(), expected.to_snapshot_bytes());
            assert_eq!(state.balance(), expected.balance());
            assert_eq!(state.transactions(), expected.transactions());
            true
        }
        Err(error) => {
            assert_eq!(live, Err(error));
            assert_eq!(state.to_snapshot_bytes(), before);
            false
        }
    }
}
