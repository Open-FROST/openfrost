use std::cell::Cell;

use bitcoin::OutPoint;

use super::canonical::MAX_UNCONFIRMED_PACKAGE;
use crate::sync::fixtures::*;
use crate::*;

// At most three selections before and after eviction, each with one visit to a
// record without stored parents. Measure the whole snapshot once and each
// removed record once.
const MAX_VISITS_PER_RECORD: usize = 2 * 3 + 2;

thread_local! {
    static VISITS: Cell<usize> = const { Cell::new(0) };
}

pub(super) fn visit() {
    VISITS.set(VISITS.get() + 1);
}

// Count work, independent of CPU speed or other tests on the machine.
fn measure(state: &mut WalletState, mut update: SyncUpdate) -> usize {
    update.max_untrusted_bytes = 0;
    VISITS.set(0);
    state.apply_sync_update(update).unwrap();
    let visits = VISITS.get();
    assert!(state.to_snapshot_bytes().len() <= MAX_SNAPSHOT_BYTES);
    visits
}

#[test]
fn hostile_value_batches_take_bounded_passes() {
    let mut state = wallet();
    let script = own();
    for (updates, count) in [(4, 16), (8, 32), (16, 64)] {
        let mut work = 0;
        for _ in 0..updates {
            let txs = (1..=count)
                .map(|tag| pending(payment(&[prev(tag)], MAX_MONEY, script.clone(), 0)))
                .collect();
            work += measure(&mut state, core(1, txs));
            assert!(state.txs().is_empty());
        }
        let limit = updates * usize::from(count) * MAX_VISITS_PER_RECORD;
        assert!(
            work <= limit,
            "{count} receipts cost {work} visits, limit {limit}"
        );
    }
}

#[test]
fn a_protected_exclusion_does_not_trigger_per_branch_rebuilds() {
    const RECEIPTS: u8 = 64;
    let mut state = wallet();
    let large = payment(&[prev(1)], MAX_MONEY, own(), 0);
    let mut txs = vec![pending(large.clone())];
    txs.extend((2..=RECEIPTS).map(|tag| pending(received(tag))));
    let mut update = core(1, txs);
    update.broadcast_txids.insert(large.txid());
    let work = measure(&mut state, update);
    let limit = usize::from(RECEIPTS) * MAX_VISITS_PER_RECORD;
    assert!(work <= limit, "measured {work} visits, limit {limit}");
    assert_eq!(state.txs().len(), 1);
}

#[test]
fn many_fallbacks_on_one_input_still_admit_the_small_payment() {
    const RIVALS: u64 = 48;
    let mut state = wallet();
    let script = own();
    let mut batch = vec![
        confirmed(received(1), 1),
        StoredTx::pending(received(2), false, false),
    ];
    for offset in 0..RIVALS {
        batch.push(pending(payment(
            &[prev(2)],
            MAX_MONEY - offset,
            script.clone(),
            0,
        )));
    }
    let limit = MAX_VISITS_PER_RECORD * batch.len();
    VISITS.set(0);
    state.apply_sync_update(core(1, batch)).unwrap();
    let visits = VISITS.get();
    assert!(visits <= limit, "measured {visits} visits, limit {limit}");
    let loaded = roundtrip(&state);
    assert_eq!(loaded.balance().untrusted_pending_sats, 100);
    assert_eq!(loaded.balance().confirmed_sats, 100);
}

#[test]
fn repeated_hostile_updates_have_a_fixed_work_budget_per_call() {
    const UPDATES: u8 = 64;
    const KEPT: usize = 4;
    let mut state = wallet();
    let script = own();
    for tag in 1..=UPDATES {
        let tx = payment(&[prev(tag)], MAX_MONEY, script.clone(), 0);
        let mut update = core(u64::from(tag), vec![pending(tx.clone())]);
        update.max_untrusted_bytes = KEPT * tx.raw_bytes().len();
        VISITS.set(0);
        state.apply_sync_update(update).unwrap();
        assert!(VISITS.get() <= (KEPT + 1) * MAX_VISITS_PER_RECORD);
        assert!(state.txs().len() <= KEPT);
        assert!(state.to_snapshot_bytes().len() <= MAX_SNAPSHOT_BYTES);
    }
    assert_eq!(
        roundtrip(&state).balance().untrusted_pending_sats,
        MAX_MONEY
    );
}

fn pending_chain(n: usize) -> Vec<StoredTx> {
    let script = own();
    let mut op = prev(1);
    let mut batch = Vec::new();
    for _ in 0..n {
        let next = payment(&[op], 100, script.clone(), 0);
        op = first(&next);
        batch.push(StoredTx::pending(next, false, false));
    }
    batch
}

fn check_order(mut batch: Vec<StoredTx>) -> WalletState {
    let mut forward = wallet();
    forward.apply_sync_update(core(2, batch.clone())).unwrap();
    let mut backward = wallet();
    batch.reverse();
    backward.apply_sync_update(core(2, batch)).unwrap();
    assert_eq!(forward.transactions(), backward.transactions());
    assert_eq!(forward.to_snapshot_bytes(), backward.to_snapshot_bytes());
    roundtrip(&backward)
}

#[test]
fn i7_the_package_limit_spares_confirmed_chains() {
    for size in [MAX_UNCONFIRMED_PACKAGE, MAX_UNCONFIRMED_PACKAGE + 1] {
        let mut batch = pending_chain(size);
        let last = batch.last_mut().unwrap();
        last.active_mempool = true;
        let id = last.verified().txid();
        let state = check_order(batch.clone());
        assert_eq!(
            state.transactions()[&id].conflicted,
            size > MAX_UNCONFIRMED_PACKAGE
        );
        let tx = batch.pop().unwrap().verified().clone();
        batch.push(confirmed(tx, 2));
        let mined = check_order(batch);
        assert!(mined.transactions().values().all(|t| t.trusted));
    }
}

#[test]
fn i7_repeated_failed_package_walks_cost_a_fixed_number_of_visits_per_record() {
    // One failed walk stops at the limit. Encoding visits each record once more.
    const VISITS_PER_RECORD: usize = MAX_UNCONFIRMED_PACKAGE + 2;
    let script = own();
    for count in [4 * MAX_UNCONFIRMED_PACKAGE, 8 * MAX_UNCONFIRMED_PACKAGE] {
        let mut batch = pending_chain(count);
        let tip = first(batch.last().unwrap().verified());
        for n in 0..count {
            let extra = OutPoint::new(prev(2).txid, n as u32);
            // The far end of the chain already spends the first input.
            let child = payment(&[prev(1), extra, tip], 1, script.clone(), 0);
            batch.push(pending(child));
        }
        let limit = VISITS_PER_RECORD * batch.len();
        VISITS.set(0);
        wallet().apply_sync_update(core(2, batch)).unwrap();
        let visits = VISITS.get();
        assert!(
            visits <= limit,
            "{count} children cost {visits} visits, limit {limit}"
        );
    }
}

#[test]
fn i7_two_parents_that_share_an_input_reject_only_their_child() {
    let a = received(1);
    let b = payment(&[prev(1)], 90, own(), 0);
    let child = payment(&[first(&a), first(&b)], 80, own(), 0);
    let id = child.txid();
    let batch = vec![
        StoredTx::pending(a, false, false),
        StoredTx::pending(b, false, false),
        pending(child),
    ];
    let state = check_order(batch);
    assert_eq!(
        state.transactions()[&id].reason,
        Some(NonCanonicalReason::Conflict)
    );
    assert_eq!(state.utxos().len(), 1);
}
