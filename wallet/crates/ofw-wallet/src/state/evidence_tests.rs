use bitcoin::OutPoint;

use crate::sync::fixtures::*;
use crate::*;

#[test]
fn a_proof_overrides_a_parent_conflict_only_while_it_survives() {
    let parent = received(1);
    let child = payment(&[first(&parent)], 90, own(), 0);
    let conflict = StoredTx::conflicted(parent.clone());
    let mut state = wallet();
    let main = chain(2, 1);
    let proof = proved(child, &main, 2);
    state
        .apply_sync_update(SyncUpdate::headers(main.clone(), 2, vec![conflict.clone()]))
        .unwrap();
    let mut state = roundtrip(&state);
    state
        .apply_sync_update(SyncUpdate::headers(main, 2, vec![proof]))
        .unwrap();
    let mut state = roundtrip(&state);
    assert_eq!(state.txs()[&parent.txid()], conflict);
    assert_eq!(state.transactions()[&parent.txid()].reason, None);
    assert_eq!(state.balance().confirmed_sats, 90);
    state
        .apply_sync_update(SyncUpdate::headers(chain(3, 2), 2, vec![]))
        .unwrap();
    let loaded = roundtrip(&state);
    assert_eq!(
        loaded.transactions()[&parent.txid()].reason,
        Some(NonCanonicalReason::ServerConflicted)
    );
    assert_eq!(loaded.balance(), Balance::default());
}

#[test]
fn a_stale_conflict_cannot_mask_invalid_confirmed_inputs() {
    let root = received(1);
    let inflated = payment(&[first(&root)], 101, own(), 0);
    let child = payment(&[first(&inflated)], 90, own(), 0);
    let mut state = wallet();
    state
        .apply_sync_update(core(1, vec![StoredTx::conflicted(inflated)]))
        .unwrap();
    let batch = vec![confirmed(root, 1), confirmed(child, 2)];
    assert_eq!(
        state.apply_sync_update(core(2, batch)),
        Err(WalletError::InvalidTransaction)
    );
}

#[test]
fn a_late_coinbase_only_blocks_pending_descendants_until_maturity() {
    let reward = payment(&[OutPoint::null()], 100, own(), 0);
    let child = payment(&[first(&reward)], 90, own(), 0);
    let next = payment(&[first(&child)], 80, own(), 0);
    let mut state = wallet();
    let batch = vec![pending(child.clone()), pending(next.clone())];
    state.apply_sync_update(core(1, batch)).unwrap();
    state
        .apply_sync_update(core(COINBASE_MATURITY - 1, vec![confirmed(reward, 1)]))
        .unwrap();
    let mut state = roundtrip(&state);
    assert!(!state.txs()[&child.txid()].disproved());
    assert_eq!(
        state.transactions()[&child.txid()].reason,
        Some(NonCanonicalReason::Immature)
    );
    assert!(state.transactions()[&next.txid()].conflicted);
    assert_eq!(state.balance().immature_sats, 100);
    state
        .apply_sync_update(core(COINBASE_MATURITY, vec![]))
        .unwrap();
    assert_eq!(roundtrip(&state).balance().untrusted_pending_sats, 80);
}

#[test]
fn a_tip_change_does_not_erase_an_impossible_amount() {
    let reward = payment(&[OutPoint::null()], 100, own(), 0);
    let spend = payment(&[first(&reward)], 101, own(), 0);
    let mut state = wallet();
    state
        .apply_sync_update(core(1, vec![pending(spend.clone())]))
        .unwrap();
    state
        .apply_sync_update(core(2, vec![confirmed(reward, 1)]))
        .unwrap();
    assert!(roundtrip(&state).txs()[&spend.txid()].disproved());
    state
        .apply_sync_update(core(COINBASE_MATURITY, vec![]))
        .unwrap();
    assert_eq!(roundtrip(&state).balance().confirmed_sats, 100);
}
