//! A backend can confirm below the checkpoint on its word. A rescan repairs a wrong block.

use bitcoin::ScriptBuf;

use super::fixtures::*;
use super::rescan_case::*;
use crate::*;

const REWARD: usize = 0;
const SPENT: usize = 1;
const MOVED: usize = 2;

impl Case {
    /// Stores a Core confirmation of one lost transaction in a block that the chain doesn't have.
    fn misplaced(&self, index: usize, height: u64) -> WalletState {
        self.reported(index, height, hash(5))
    }

    fn reported(&self, index: usize, height: u64, block: bitcoin::BlockHash) -> WalletState {
        let mut state = self.state.clone();
        let record = StoredTx::core_confirmed(self.lost[index].clone(), height, block);
        // The first Core sync drops the retained headers, so the second one is checked against none.
        for txs in [vec![], vec![record]] {
            let update = SyncUpdate::core(state.tip(), txs);
            state.apply_sync_update(update).unwrap();
        }
        roundtrip(&state)
    }

    fn repaired(&self, state: &WalletState, start: u64, txs: Vec<StoredTx>) -> WalletState {
        let mut state = state.clone();
        state
            .apply_sync_update(SyncUpdate::rescan(self.rebuilt(start, TIP), DEPTH, txs))
            .unwrap();
        roundtrip(&state)
    }

    fn record<'a>(&self, state: &'a WalletState, index: usize) -> &'a StoredTx {
        &state.txs()[&self.lost[index].txid()]
    }
}

fn confirmed_sats(state: &WalletState) -> u64 {
    state.balance().confirmed_sats
}

#[test]
fn a_rescan_repairs_a_wrong_block_anywhere_above_its_start() {
    let case = Case::new();
    let known = confirmed_sats(&case.state);
    let proof = case.proved(MOVED, &case.full);
    let waits = pending(case.lost[MOVED].clone());
    let gone = StoredTx::conflicted(case.lost[MOVED].clone());
    // Core can also be wrong above the committed checkpoint, once it has reset the headers there.
    for height in [PERIOD, PERIOD + 1, FLOOR - 1, FLOOR + 1] {
        let state = case.misplaced(MOVED, height);
        assert_eq!(confirmed_sats(&state), known + 100);
        for (batch, record, sats) in [
            (vec![proof.clone()], &proof, 100),
            (vec![waits.clone()], &waits, 0),
            (vec![], &gone, 0),
        ] {
            let state = case.repaired(&state, PERIOD, batch);
            assert_eq!(case.record(&state, MOVED), record);
            assert_eq!(confirmed_sats(&state), known + sats);
            let used = state.derivation().highest_used(KeychainKind::External);
            assert_eq!(used, Some(1));
            assert_eq!(state.header_chain(), case.state.header_chain());
        }
    }
}

#[test]
fn a_block_of_the_chain_at_another_height_is_wrong_too() {
    let case = Case::new();
    let block = case.full.hash_at(LOST_AT).unwrap();
    for height in [PERIOD - 1, PERIOD + 1] {
        let state = case.reported(MOVED, height, block);
        let state = case.repaired(&state, PERIOD, vec![case.proved(MOVED, &case.full)]);
        assert_eq!(case.record(&state, MOVED), &case.proved(MOVED, &case.full));
    }
}

#[test]
fn a_right_block_stays_and_one_below_the_start_waits_for_an_earlier_rescan() {
    let case = Case::new();
    let state = case.reported(MOVED, LOST_AT, case.full.hash_at(LOST_AT).unwrap());
    let kept = case.repaired(&state, PERIOD, vec![]);
    assert_eq!(case.record(&kept, MOVED), case.record(&state, MOVED));
    let state = case.misplaced(MOVED, PERIOD - 1);
    let kept = case.repaired(&state, PERIOD, vec![]);
    assert_eq!(case.record(&kept, MOVED), case.record(&state, MOVED));
    let gone = case.repaired(&kept, 0, vec![]);
    assert!(case.record(&gone, MOVED).server_conflicted());
    let proof = case.proved(MOVED, &case.full);
    let found = case.repaired(&gone, 0, vec![proof.clone()]);
    assert_eq!(case.record(&found, MOVED), &proof);
    let again = case.repaired(&found, 0, vec![proof]);
    assert_eq!(again.to_snapshot_bytes(), found.to_snapshot_bytes());
}

#[test]
fn a_pending_child_leaves_and_returns_with_its_parent() {
    let case = Case::new();
    let mut state = case.misplaced(MOVED, LOST_AT + 1);
    let child = paid(&[first(&case.lost[MOVED])], 80, 0);
    let tip = state.tip();
    state
        .apply_sync_update(SyncUpdate::core(tip, vec![pending(child.clone())]))
        .unwrap();
    let before = state.balance();
    let gone = case.repaired(&state, PERIOD, vec![]);
    let reason = |s: &WalletState| s.transactions()[&child.txid()].reason;
    assert_eq!(reason(&gone), Some(NonCanonicalReason::Ancestor));
    let lost = before.untrusted_pending_sats - gone.balance().untrusted_pending_sats;
    assert_eq!(lost, 80);
    let proof = case.proved(MOVED, &case.full);
    let back = case.repaired(&gone, PERIOD, vec![proof]);
    assert_eq!((reason(&back), back.balance()), (None, before));
}

#[test]
fn a_confirmed_child_still_implies_its_parent() {
    let case = Case::new();
    let state = case.misplaced(SPENT, LOST_AT + 1);
    let next = case.repaired(&state, PERIOD, vec![]);
    let record = case.record(&next, SPENT);
    assert!(record.anchor().is_none() && record.server_conflicted());
    let summary = next.transactions()[&case.lost[SPENT].txid()];
    assert!(summary.confirmations > 0 && summary.reason.is_none());
    assert_eq!(next.balance(), state.balance());
}

#[test]
fn a_reward_in_a_wrong_block_is_proved_again_or_becomes_an_orphan() {
    let case = Case::new();
    let known = confirmed_sats(&case.state);
    let state = case.misplaced(REWARD, LOST_AT + 1);
    assert_eq!(confirmed_sats(&state), known + 50);
    let proof = case.proved(REWARD, &case.full);
    let found = case.repaired(&state, PERIOD, vec![proof.clone()]);
    assert_eq!(case.record(&found, REWARD), &proof);
    assert_eq!(confirmed_sats(&found), known + 50);
    let orphan = StoredTx::conflicted(case.lost[REWARD].clone());
    let live = pending(case.lost[REWARD].clone());
    for batch in [vec![], vec![orphan.clone()], vec![live]] {
        let gone = case.repaired(&state, PERIOD, batch);
        assert_eq!(case.record(&gone, REWARD), &orphan);
        assert_eq!(confirmed_sats(&gone), known);
    }
}

#[test]
fn a_fault_during_a_repair_keeps_the_wrong_block_until_the_save() {
    let case = Case::new();
    let state = case.misplaced(MOVED, FLOOR - 1);
    for proved in [true, false] {
        sweep_faults(&state, || {
            let chain = case.rebuilt(PERIOD, TIP);
            let proof = proved.then(|| case.proved(MOVED, &chain));
            SyncUpdate::rescan(chain, DEPTH, proof.into_iter().collect())
        });
    }
}

#[test]
fn a_spend_in_a_wrong_block_gives_its_coin_back() {
    let case = Case::new();
    let mut state = case.reported(MOVED, LOST_AT, case.full.hash_at(LOST_AT).unwrap());
    let before = state.balance();
    let spend = payment(&[first(&case.lost[MOVED])], 80, ScriptBuf::new(), 0);
    let record = StoredTx::core_confirmed(spend.clone(), LOST_AT + 1, hash(5));
    let update = SyncUpdate::core(state.tip(), vec![record]);
    state.apply_sync_update(update).unwrap();
    assert_eq!(confirmed_sats(&state), before.confirmed_sats - 100);
    let next = case.repaired(&state, PERIOD, vec![]);
    assert_eq!(next.balance(), before);
    let reason = next.transactions()[&spend.txid()].reason;
    assert_eq!(reason, Some(NonCanonicalReason::ServerConflicted));
}

#[test]
fn a_broadcast_mark_outlasts_the_storage_limit_only_if_the_batch_repeats_it() {
    let case = Case::new();
    let state = case.misplaced(MOVED, LOST_AT + 1);
    let sent = waiting().txid();
    // The wallet also holds one conflict. The disconnected payment loses its protection.
    for (marks, count) in [(vec![sent], 2), (vec![], 3)] {
        let mut update = SyncUpdate::rescan(case.rebuilt(PERIOD, TIP), DEPTH, vec![]);
        update.max_untrusted_bytes = 0;
        update.broadcast_txids = marks.iter().copied().collect();
        let mut next = state.clone();
        let report = next.apply_sync_update(update).unwrap();
        assert_eq!(report.warnings, [SyncWarning::EvictedUntrusted { count }]);
        let next = roundtrip(&next);
        assert_eq!(next.txs().contains_key(&sent), !marks.is_empty());
        assert!(!next.txs().contains_key(&case.lost[MOVED].txid()));
        assert_eq!(confirmed_sats(&next), confirmed_sats(&case.state));
    }
}
