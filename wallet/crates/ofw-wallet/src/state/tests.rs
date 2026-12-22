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

#[test]
fn losing_an_implied_coinbase_on_a_fork_is_not_permanent_disproof() {
    let reward = payment(&[OutPoint::null()], 100, own(), 0);
    let spend = payment(&[first(&reward)], 90, own(), 0);
    let height = COINBASE_MATURITY + 1;
    let mut state = wallet();
    let headers = chain(height, 1);
    let batch = vec![
        pending(reward.clone()),
        proved(spend.clone(), &headers, height),
    ];
    state
        .apply_sync_update(SyncUpdate::headers(headers, height, batch))
        .unwrap();
    let fork = chain(height + 1, 2);
    state
        .apply_sync_update(SyncUpdate::headers(fork.clone(), height, vec![]))
        .unwrap();
    let mut restored = roundtrip(&state);
    assert!(restored.transactions()[&spend.txid()].conflicted);
    assert!(!restored.txs()[&spend.txid()].disproved());
    let mut anchored = proved(reward, &fork, 1);
    anchored.anchor.as_mut().unwrap().provenance = AnchorProvenance::SpvVerified { tx_index: 0 };
    let batch = vec![anchored, pending(spend.clone())];
    restored
        .apply_sync_update(SyncUpdate::headers(fork, height, batch))
        .unwrap();
    assert!(!roundtrip(&restored).transactions()[&spend.txid()].conflicted);
}

#[test]
fn an_impossible_server_conflict_also_keeps_the_local_evidence() {
    let parent = received(1);
    let bad = payment(&[OutPoint::new(parent.txid(), 1)], 90, own(), 0);
    let entries = vec![confirmed(parent, 1), StoredTx::conflicted(bad.clone())];
    let mut state = wallet();
    state.apply_sync_update(core(2, entries)).unwrap();
    let restored = roundtrip(&state);
    assert!(restored.txs()[&bad.txid()].disproved());
    assert!(restored.txs()[&bad.txid()].server_conflicted());
    assert_eq!(
        restored.transactions()[&bad.txid()].reason,
        Some(NonCanonicalReason::Disproved)
    );
}

#[test]
fn a_foreign_descendant_can_decide_a_wallet_conflict() {
    let parent = payment(&[prev(1)], 100, bitcoin::ScriptBuf::new(), 0);
    let child = payment(&[first(&parent)], 90, bitcoin::ScriptBuf::new(), 0);
    let rival = received(1);
    let entries = vec![
        StoredTx::pending(parent, false, false),
        StoredTx::pending(child, true, true),
        pending(rival.clone()),
    ];
    let mut state = wallet();
    state.apply_sync_update(core(3, entries)).unwrap();
    let restored = roundtrip(&state);
    assert_eq!(restored.txs().len(), 3);
    assert_eq!(restored.transactions().len(), 1);
    assert_eq!(
        restored.transactions()[&rival.txid()].reason,
        Some(NonCanonicalReason::Conflict)
    );
    assert_eq!(restored.balance(), Balance::default());
}

#[test]
fn value_exclusion_repeats_and_breaks_ties_by_txid() {
    let claims = [1, 2, 3].map(|n| payment(&[prev(n)], MAX_MONEY, own(), 0));
    let smallest = claims.iter().map(VerifiedTx::txid).min().unwrap();
    let mut state = wallet();
    let updates = claims.iter().cloned().map(pending).collect();
    state.apply_sync_update(core(3, updates)).unwrap();
    let loaded = roundtrip(&state);
    for (id, tx) in loaded.transactions() {
        let reason = (*id != smallest).then_some(NonCanonicalReason::Excluded);
        assert_eq!(tx.reason, reason);
        assert!(!loaded.txs()[id].server_conflicted());
    }
    assert_eq!(loaded.balance().untrusted_pending_sats, MAX_MONEY);
}
