use bitcoin::{OutPoint, ScriptBuf};

use super::fixtures::*;
use crate::*;

fn foreign(tag: u8, value: u64) -> VerifiedTx {
    payment(&[prev(tag)], value, ScriptBuf::new(), 0)
}

#[test]
fn i7_foreign_conflicts_reach_wallet_descendants_after_reload() {
    let parent = foreign(1, 100);
    let child = payment(&[first(&parent)], 90, own(), 0);
    let mut state = wallet();
    let batch = vec![StoredTx::conflicted(parent), pending(child.clone())];
    state.apply_sync_update(core(2, batch)).unwrap();
    assert!(roundtrip(&state).transactions()[&child.txid()].conflicted);
    assert!(state.utxos().is_empty());
}

#[test]
fn i7_foreign_winner_invalidates_the_losing_branch_only() {
    let parent = foreign(1, 100);
    let winner = foreign(1, 80);
    let child = payment(&[first(&parent)], 90, own(), 0);
    let mut state = wallet();
    let batch = vec![
        pending(parent),
        confirmed(winner, 1),
        pending(child.clone()),
        pending(received(3)),
    ];
    state.apply_sync_update(core(2, batch)).unwrap();
    let loaded = roundtrip(&state);
    assert!(loaded.transactions()[&child.txid()].conflicted);
    assert_eq!(loaded.transactions().len(), 2);
    assert_eq!(loaded.balance().untrusted_pending_sats, 100);
}

#[test]
fn i7_foreign_coinbase_disconnect_reaches_pending_child() {
    let headers = chain(COINBASE_MATURITY, 1);
    let parent = payment(&[OutPoint::null()], 100, ScriptBuf::new(), 0);
    let child = payment(&[first(&parent)], 90, own(), 0);
    let mut mined = proved(parent, &headers, 1);
    mined.anchor.as_mut().unwrap().provenance = AnchorProvenance::SpvVerified { tx_index: 0 };
    let update = SyncUpdate::headers(
        headers,
        COINBASE_MATURITY,
        vec![mined, pending(child.clone())],
    );
    let mut state = wallet();
    state.apply_sync_update(update).unwrap();
    let mut state = roundtrip(&state);
    assert_eq!(state.balance().untrusted_pending_sats, 90);
    let fork = chain(COINBASE_MATURITY + 1, 2);
    state
        .apply_sync_update(SyncUpdate::headers(fork, COINBASE_MATURITY, vec![]))
        .unwrap();
    assert!(roundtrip(&state).transactions()[&child.txid()].conflicted);
    assert_eq!(state.balance(), Balance::default());
}

fn late_parents(child: VerifiedTx, parents: Vec<VerifiedTx>, report_conflict: bool) {
    let grandchild = payment(&[first(&child)], 1, own(), 0);
    let mut state = wallet();
    let pending = vec![pending(child.clone()), pending(grandchild.clone())];
    state.apply_sync_update(core(1, pending)).unwrap();
    let mut state = roundtrip(&state);
    let mut batch: Vec<_> = parents.into_iter().map(|p| confirmed(p, 1)).collect();
    if report_conflict {
        batch.push(StoredTx::conflicted(child.clone()));
    }
    state.apply_sync_update(core(2, batch)).unwrap();
    let loaded = roundtrip(&state);
    for id in [child.txid(), grandchild.txid()] {
        assert!(loaded.transactions()[&id].conflicted);
    }
    assert_eq!(loaded.balance().untrusted_pending_sats, 0);
}

#[test]
fn i7_a_late_parent_exposes_a_bad_index_without_blocking_progress() {
    let parent = received(1);
    let bad = payment(&[OutPoint::new(parent.txid(), 1)], 90, own(), 0);
    late_parents(bad, vec![parent], false);
}

#[test]
fn i7_a_conflict_report_can_retire_an_inflated_receipt() {
    let parent = received(1);
    let bad = payment(&[first(&parent)], 101, own(), 0);
    late_parents(bad, vec![parent], true);
}

#[test]
fn i7_late_known_amounts_above_the_limit_quarantine_the_spend() {
    let parents = vec![foreign(1, MAX_MONEY), foreign(2, 1)];
    let inputs = parents.iter().map(first).collect::<Vec<_>>();
    late_parents(payment(&inputs, 90, own(), 0), parents, false);
}

#[test]
fn i7_a_higher_priority_spend_can_wait_for_an_extra_parent() {
    let base = received(1);
    let low = payment(&[first(&base)], 95, ScriptBuf::new(), 0);
    let extra = (2..=u8::MAX)
        .map(received)
        .find(|p| p.txid() < low.txid())
        .unwrap();
    let high = payment(&[first(&base), first(&extra)], 180, ScriptBuf::new(), 0);
    let batch = vec![
        confirmed(base, 1),
        pending(extra),
        pending(low.clone()),
        StoredTx::pending(high.clone(), true, true),
    ];
    let mut state = wallet();
    state.apply_sync_update(core(1, batch)).unwrap();
    let restored = roundtrip(&state);
    assert!(!restored.transactions()[&high.txid()].conflicted);
    assert!(restored.transactions()[&low.txid()].conflicted);
    assert_eq!(restored.balance(), Balance::default());
}

#[test]
fn i7_a_child_cannot_raise_its_parent_above_a_better_spend() {
    let parent = received(1);
    let rival = payment(&[prev(1)], 90, own(), 0);
    let child = payment(&[first(&parent)], 80, own(), 0);
    let batch = vec![
        StoredTx::pending(parent, false, false),
        pending(rival),
        StoredTx::pending(child.clone(), true, true),
    ];
    let mut state = wallet();
    state.apply_sync_update(core(1, batch)).unwrap();
    assert!(roundtrip(&state).transactions()[&child.txid()].conflicted);
    assert_eq!(state.balance().untrusted_pending_sats, 90);
}

#[test]
fn i7_a_spend_contesting_its_parent_cannot_stall_the_graph() {
    let parent = received(1);
    let child = payment(&[first(&parent), prev(1)], 90, own(), 0);
    let entries = vec![
        pending(parent),
        StoredTx::pending(child.clone(), true, true),
    ];
    let mut state = wallet();
    state.apply_sync_update(core(1, entries)).unwrap();
    assert!(roundtrip(&state).transactions()[&child.txid()].conflicted);
    assert_eq!(state.balance().untrusted_pending_sats, 100);
}

#[test]
fn i7_repeating_an_old_claim_cannot_block_a_late_parent() {
    let parent = received(1);
    let child = payment(&[first(&parent)], 101, own(), 0);
    let mut state = wallet();
    state
        .apply_sync_update(core(1, vec![pending(child.clone())]))
        .unwrap();
    let entries = vec![pending(child.clone()), confirmed(parent, 2)];
    state.apply_sync_update(core(2, entries)).unwrap();
    let loaded = roundtrip(&state);
    assert!(loaded.transactions()[&child.txid()].conflicted);
    assert_eq!(loaded.balance().confirmed_sats, 100);
}

#[test]
fn i7_a_spend_contesting_its_parent_cannot_reorder_a_second_input() {
    let base = received(1);
    let extra = received(2);
    let impossible = payment(&[first(&extra), prev(2)], 90, own(), 0);
    let low = payment(&[first(&base)], 80, own(), 0);
    let high = payment(&[first(&base), first(&extra)], 175, own(), 0);
    let entries = vec![
        confirmed(base, 1),
        StoredTx::pending(extra, false, false),
        pending(impossible.clone()),
        pending(low.clone()),
        StoredTx::pending(high.clone(), true, true),
    ];
    let mut state = wallet();
    state.apply_sync_update(core(1, entries)).unwrap();
    let loaded = roundtrip(&state);
    assert!(loaded.transactions()[&impossible.txid()].conflicted);
    assert!(!loaded.transactions()[&high.txid()].conflicted);
    assert!(loaded.transactions()[&low.txid()].conflicted);
    assert_eq!(loaded.balance().untrusted_pending_sats, 175);
}
