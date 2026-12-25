use bitcoin::{OutPoint, ScriptBuf};

use crate::sync::fixtures::*;
use crate::*;

fn labeled_spend(inputs: &[OutPoint]) -> (WalletState, VerifiedTx) {
    let coin = received(1);
    let mut all = vec![first(&coin)];
    all.extend_from_slice(inputs);
    let spend = payment(&all, 90, own(), 0);
    let mut state = wallet();
    let mut labels = LabelStore::new(NET);
    labels
        .set_label(Bip329Type::Tx, &spend.txid().to_string(), None, "retain")
        .unwrap();
    state.replace_labels(labels).unwrap();
    let entries = vec![
        confirmed(coin, 1),
        StoredTx::pending(spend.clone(), true, true),
    ];
    state.apply_sync_update(core(2, entries)).unwrap();
    (state, spend)
}

fn check_eviction(mut state: WalletState, spend: VerifiedTx, count: usize) {
    let id = spend.txid();
    assert!(state.transactions()[&id].conflicted);
    let mut update = core(2, vec![]);
    update.max_untrusted_bytes = 0;
    let report = state.apply_sync_update(update).unwrap();
    assert_eq!(report.warnings, [SyncWarning::EvictedUntrusted { count }]);
    assert_eq!(state.balance().confirmed_sats, 100);
    let mut loaded = roundtrip(&state);
    loaded.apply_sync_update(core(3, vec![])).unwrap();
    assert_eq!(loaded.balance().spendable_sats, 100);
    assert_eq!(loaded.txs()[&id], StoredTx::conflicted(spend.clone()));
    loaded
        .apply_sync_update(core(4, vec![pending(spend)]))
        .unwrap();
    assert!(!roundtrip(&loaded).transactions()[&id].conflicted);
    assert_eq!(loaded.balance().confirmed_sats, 0);
}

#[test]
fn i8_losing_a_foreign_parent_with_a_confirmed_rival_keeps_the_coin() {
    let parent = payment(&[prev(2)], 50, ScriptBuf::new(), 0);
    let (mut state, spend) = labeled_spend(&[first(&parent)]);
    let rival = payment(&[prev(2)], 40, ScriptBuf::new(), 0);
    state
        .apply_sync_update(core(2, vec![confirmed(rival, 1), pending(parent)]))
        .unwrap();
    check_eviction(state, spend, 1);
}

#[test]
fn i8_losing_a_parent_with_a_server_conflict_keeps_the_coin() {
    let parent = payment(&[prev(2)], 50, ScriptBuf::new(), 0);
    let (mut state, spend) = labeled_spend(&[first(&parent)]);
    state
        .apply_sync_update(core(2, vec![StoredTx::conflicted(parent)]))
        .unwrap();
    check_eviction(state, spend, 1);
}

fn late_funding(input: OutPoint, funding: StoredTx) {
    let parent = payment(&[input], 50, ScriptBuf::new(), 0);
    let (mut state, spend) = labeled_spend(&[first(&parent)]);
    state
        .apply_sync_update(core(2, vec![pending(parent)]))
        .unwrap();
    state.apply_sync_update(core(2, vec![funding])).unwrap();
    check_eviction(state, spend, 1);
}

#[test]
fn i8_losing_a_disproved_parent_keeps_the_coin() {
    let funding = payment(&[prev(2)], 49, ScriptBuf::new(), 0);
    late_funding(first(&funding), confirmed(funding, 1));
}

#[test]
fn i8_losing_an_immature_spend_keeps_the_coin() {
    let reward = payment(&[OutPoint::null()], 50, ScriptBuf::new(), 0);
    late_funding(first(&reward), confirmed(reward, 1));
}

#[test]
fn i8_losing_both_sides_of_a_package_collision_keeps_the_coin() {
    let left = payment(&[prev(2)], 50, ScriptBuf::new(), 0);
    let right = payment(&[prev(2)], 49, ScriptBuf::new(), 0);
    let (mut state, spend) = labeled_spend(&[first(&left), first(&right)]);
    state
        .apply_sync_update(core(2, vec![pending(left), pending(right)]))
        .unwrap();
    assert_eq!(
        state.transactions()[&spend.txid()].reason,
        Some(NonCanonicalReason::Conflict)
    );
    check_eviction(state, spend, 2);
}

#[test]
fn i8_losing_a_canonical_parent_preserves_a_canonical_spend() {
    let parent = payment(&[prev(2)], 50, ScriptBuf::new(), 0);
    let (mut state, spend) = labeled_spend(&[first(&parent)]);
    let mut update = core(2, vec![pending(parent.clone())]);
    update.max_untrusted_bytes = 0;
    state.apply_sync_update(update).unwrap();
    let loaded = roundtrip(&state);
    assert!(!loaded.txs().contains_key(&parent.txid()));
    assert!(!loaded.transactions()[&spend.txid()].conflicted);
    assert!(loaded.txs()[&spend.txid()].active_mempool());
    assert_eq!(loaded.balance().confirmed_sats, 0);
}

#[test]
fn i8_loss_reaches_through_a_retained_canonical_parent() {
    let foreign = payment(&[prev(2)], 50, ScriptBuf::new(), 0);
    let middle = payment(&[first(&foreign)], 49, own(), 0);
    let (mut state, spend) = labeled_spend(&[first(&middle), prev(2)]);
    state
        .apply_sync_update(core(2, vec![pending(foreign), pending(middle.clone())]))
        .unwrap();
    assert!(!state.transactions()[&middle.txid()].conflicted);
    check_eviction(state, spend, 1);
}

// An immature reward, a proved coin and a proved spend of an unanchored parent.
fn confirmed_history(headers: &HeaderChain, coin: VerifiedTx) -> Vec<StoredTx> {
    let mut reward = proved(payment(&[OutPoint::null()], 5, own(), 0), headers, 1);
    reward.anchor.as_mut().unwrap().provenance = AnchorProvenance::SpvVerified { tx_index: 0 };
    let implied = received(3);
    let end = payment(&[first(&implied)], 70, own(), 0);
    vec![
        reward,
        proved(coin, headers, 2),
        StoredTx::conflicted(implied),
        proved(end, headers, 3),
    ]
}

#[test]
fn i8_eviction_leaves_every_anchor_and_implied_confirmation_alone() {
    let headers = chain(3, 1);
    let coin = received(1);
    let foreign = payment(&[prev(2)], 50, ScriptBuf::new(), 0);
    let spend = payment(&[first(&coin), first(&foreign)], 90, own(), 0);
    let history = confirmed_history(&headers, coin);
    let mut batch = history.clone();
    batch.extend([StoredTx::conflicted(foreign), pending(spend.clone())]);
    let mut update = SyncUpdate::headers(headers, 3, batch);
    update.max_untrusted_bytes = 0;
    update.broadcast_txids.insert(spend.txid());
    let mut state = wallet();
    state.apply_sync_update(update).unwrap();
    let mut loaded = roundtrip(&state);
    let id = spend.txid();
    assert_eq!(loaded.txs().len(), history.len() + 1);
    assert_eq!(loaded.txs()[&id], StoredTx::conflicted(spend.clone()));
    for record in history {
        assert_eq!(loaded.txs()[&record.verified().txid()], record);
    }
    let child = payment(&[first(&spend)], 80, own(), 0);
    let update = core(4, vec![confirmed(child, 4)]);
    loaded.apply_sync_update(update).unwrap();
    assert_eq!(roundtrip(&loaded).transactions()[&id].reason, None);
    assert_eq!(loaded.balance().confirmed_sats, 150);
}

#[test]
fn i8_a_disproved_parent_cannot_have_an_anchored_child() {
    let funding = payment(&[prev(2)], 49, ScriptBuf::new(), 0);
    let parent = payment(&[first(&funding)], 50, own(), 0);
    let child = payment(&[first(&parent)], 40, own(), 0);
    let mut state = wallet();
    for entry in [pending(parent.clone()), confirmed(funding, 1)] {
        state.apply_sync_update(core(1, vec![entry])).unwrap();
    }
    assert!(state.txs()[&parent.txid()].disproved());
    assert_eq!(
        state.apply_sync_update(core(2, vec![confirmed(child, 2)])),
        Err(WalletError::InvalidTransaction)
    );
}

#[test]
fn i8_a_disconnected_record_never_encodes_longer() {
    let tx = received(1);
    let mut disproved = pending(tx.clone());
    disproved.disproved = true;
    let records = [
        StoredTx::pending(tx.clone(), false, false),
        StoredTx::pending(tx.clone(), true, true),
        disproved,
        StoredTx::conflicted(tx.clone()),
        confirmed(tx.clone(), 1),
        proved(tx, &chain(1, 1), 1),
    ];
    for mut record in records {
        let before = record.snapshot_len();
        record.disconnect();
        assert!(record.snapshot_len() <= before);
    }
}
