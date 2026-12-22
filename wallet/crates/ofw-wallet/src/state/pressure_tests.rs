use bitcoin::ScriptBuf;

use crate::sync::fixtures::*;
use crate::*;

fn trim(state: &mut WalletState, mut update: SyncUpdate, count: usize) {
    update.max_untrusted_bytes = 0;
    let report = state.apply_sync_update(update).unwrap();
    assert_eq!(report.warnings, [SyncWarning::EvictedUntrusted { count }]);
    *state = roundtrip(state);
}

#[test]
fn removing_the_fallback_cannot_turn_a_value_exclusion_into_a_server_report() {
    let large = payment(&[prev(1)], MAX_MONEY, own(), 0);
    let fallback = StoredTx::pending(received(1), false, false);
    let support = received(2);
    let mut update = core(
        2,
        vec![pending(large.clone()), fallback, pending(support.clone())],
    );
    update
        .broadcast_txids
        .extend([large.txid(), support.txid()]);
    let mut state = wallet();
    trim(&mut state, update, 1);
    assert_eq!(state.txs()[&large.txid()], pending(large.clone()));
    assert_eq!(
        state.transactions()[&large.txid()].reason,
        Some(NonCanonicalReason::Excluded)
    );
    state
        .apply_sync_update(core(3, vec![StoredTx::conflicted(support)]))
        .unwrap();
    assert_eq!(
        roundtrip(&state).balance().untrusted_pending_sats,
        MAX_MONEY
    );
}

#[test]
fn dropping_the_winner_keeps_the_rivals_actual_mempool_status() {
    let winner = StoredTx::pending(received(1), true, true);
    let other = pending(payment(&[prev(1)], 90, own(), 0));
    let id = other.verified().txid();
    let mut update = core(2, vec![winner, other.clone()]);
    update.broadcast_txids.insert(id);
    let mut state = wallet();
    trim(&mut state, update, 1);
    assert_eq!(state.txs()[&id], other);
    assert_eq!(state.transactions()[&id].reason, None);
}

#[test]
fn every_retained_supporting_receipt_uses_the_raw_budget() {
    let large = payment(&[prev(1)], MAX_MONEY, own(), 0);
    let small = received(2);
    let mut update = core(
        2,
        vec![
            pending(large.clone()),
            pending(small.clone()),
            pending(received(3)),
        ],
    );
    update.broadcast_txids.insert(large.txid());
    update.max_untrusted_bytes = small.raw_bytes().len();
    let mut state = wallet();
    let report = state.apply_sync_update(update).unwrap();
    assert_eq!(
        report.warnings,
        [SyncWarning::EvictedUntrusted { count: 1 }]
    );
    assert_eq!(roundtrip(&state).balance().untrusted_pending_sats, 100);
    let mut update = core(3, vec![]);
    update.broadcast_txids.insert(large.txid());
    trim(&mut state, update, 1);
    assert_eq!(state.balance().untrusted_pending_sats, MAX_MONEY);
}

#[test]
fn a_foreign_parent_cannot_bypass_the_budget_through_a_mixed_spend() {
    let funding = received(1);
    let foreign = payment(&[prev(2)], 100, ScriptBuf::new(), MIB);
    let spend = payment(&[first(&funding), first(&foreign)], 120, own(), 0);
    let entries = vec![
        confirmed(funding.clone(), 1),
        pending(foreign),
        pending(spend),
    ];
    let mut state = wallet();
    trim(&mut state, core(2, entries), 2);
    assert_eq!(state.txs().len(), 1);
    assert!(state.txs().contains_key(&funding.txid()));
}

#[test]
fn repeated_unverified_receipts_and_spends_cannot_fill_the_snapshot() {
    const UPDATES: u8 = 9;
    let mut state = wallet();
    for tag in 1..=UPDATES {
        let parent = payment(&[prev(tag)], 100, own(), 2 * MIB);
        let spend = payment(&[first(&parent)], 90, own(), 0);
        let entries = vec![pending(parent), StoredTx::pending(spend, true, true)];
        state
            .apply_sync_update(core(u64::from(tag), entries))
            .unwrap();
        assert!(state.to_snapshot_bytes().len() <= MAX_SNAPSHOT_BYTES);
    }
    assert!(roundtrip(&state).txs().is_empty());
}
