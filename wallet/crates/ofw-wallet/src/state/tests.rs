use bitcoin::OutPoint;

use crate::sync::fixtures::*;
use crate::*;

#[test]
fn i7_a_disproved_claim_stays_dead_after_its_parent_is_missing() {
    let mut state = wallet();
    let parent = received(1);
    let child = payment(&[OutPoint::new(parent.txid(), 1)], 90, own(), 0);
    state
        .apply_sync_update(core(1, vec![pending(child.clone())]))
        .unwrap();
    state
        .apply_sync_update(core(2, vec![pending(parent.clone())]))
        .unwrap();
    let mut state = roundtrip(&state);
    assert!(state.transactions()[&child.txid()].conflicted);
    // Simulate a retained record whose original evidence is no longer available.
    state.txs.remove(&parent.txid());
    for record in [StoredTx::conflicted(child.clone()), pending(child.clone())] {
        state.apply_sync_update(core(2, vec![record])).unwrap();
        state = roundtrip(&state);
        assert!(state.transactions()[&child.txid()].conflicted);
        assert_eq!(state.balance(), Balance::default());
    }
}

#[test]
fn i7_disproof_does_not_fabricate_a_server_conflict() {
    let mut state = wallet();
    let parent = received(1);
    let child = payment(&[OutPoint::new(parent.txid(), 1)], 90, own(), 0);
    state
        .apply_sync_update(core(1, vec![pending(child.clone())]))
        .unwrap();
    state
        .apply_sync_update(core(2, vec![confirmed(parent, 1)]))
        .unwrap();
    let restored = roundtrip(&state);
    assert!(restored.transactions()[&child.txid()].conflicted);
    assert!(restored.txs()[&child.txid()].disproved());
    assert!(!restored.txs()[&child.txid()].server_conflicted());
}
