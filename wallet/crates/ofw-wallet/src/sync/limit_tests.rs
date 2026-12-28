use bitcoin::ScriptBuf;

use super::fixtures::*;
use crate::*;

fn limited(entries: Vec<StoredTx>) -> SyncUpdate {
    let mut update = core(2, entries);
    update.max_untrusted_bytes = 0;
    update
}

#[test]
fn i8_a_retained_spend_can_claim_its_inputs_after_removing_the_winner() {
    let funding = received(1);
    let winner = received(2);
    let loser = payment(&[prev(2), first(&funding)], 95, ScriptBuf::new(), 0);
    let mut state = wallet();
    let mut update = limited(vec![
        confirmed(funding.clone(), 1),
        pending(winner.clone()),
        StoredTx::pending(loser.clone(), false, false),
    ]);
    update.broadcast_txids.insert(loser.txid());
    state.apply_sync_update(update).unwrap();
    let loaded = roundtrip(&state);
    assert!(!loaded.txs().contains_key(&winner.txid()));
    assert!(!loaded.transactions()[&loser.txid()].conflicted);
    assert!(!loaded.txs()[&loser.txid()].server_conflicted());
    assert_eq!(loaded.balance().spendable_sats, 0);
    assert!(!loaded.utxos().contains_key(&first(&funding)));
}

#[test]
fn i8_eviction_cannot_revive_a_labeled_descendant_of_a_conflict() {
    let parent = StoredTx::conflicted(received(1));
    let child = payment(&[first(parent.verified())], 90, own(), 0);
    let mut state = wallet();
    let mut labels = LabelStore::new(NET);
    labels
        .set_label(Bip329Type::Tx, &child.txid().to_string(), None, "retain")
        .unwrap();
    state.replace_labels(labels).unwrap();
    state
        .apply_sync_update(limited(vec![parent, pending(child.clone())]))
        .unwrap();
    let loaded = roundtrip(&state);
    assert_eq!(loaded.txs().len(), 2);
    assert!(loaded.transactions()[&child.txid()].conflicted);
    assert_eq!(loaded.balance(), Balance::default());
}

#[test]
fn i8_the_server_trust_flag_alone_cannot_protect_a_receipt() {
    let mut state = wallet();
    let incoming = [true, false]
        .into_iter()
        .enumerate()
        .map(|(n, active)| StoredTx::pending(received(n as u8 + 1), active, true))
        .collect();
    let report = state.apply_sync_update(limited(incoming)).unwrap();
    assert_eq!(
        report.warnings,
        [SyncWarning::EvictedUntrusted { count: 2 }]
    );
    assert!(roundtrip(&state).txs().is_empty());
}

#[test]
fn i8_conflicted_wallet_spends_are_eligible_under_both_caps() {
    let mut state = wallet();
    let parent = received(1);
    let input = first(&parent);
    let win = payment(&[input], 99, ScriptBuf::new(), 0);
    let confirmed = vec![confirmed(parent, 1), confirmed(win, 2)];
    state.apply_sync_update(core(2, confirmed)).unwrap();
    let size = state.to_snapshot_bytes().len();
    for n in 1..=5 {
        let tx = payment(&[input], n, ScriptBuf::new(), 7 * MIB / 2);
        let update = core(2, vec![StoredTx::pending(tx, true, true)]);
        let report = state.apply_sync_update(update).unwrap();
        assert_eq!(
            report.warnings,
            [SyncWarning::EvictedUntrusted { count: 1 }]
        );
        assert_eq!(state.to_snapshot_bytes().len(), size);
    }
    assert_eq!(roundtrip(&state).balance(), Balance::default());
}

#[test]
fn i7_a_pending_claim_cannot_block_a_later_confirmed_or_pending_payment() {
    for real in [confirmed(received(2), 2), pending(received(2))] {
        let fake = payment(&[prev(1)], MAX_MONEY, own(), 0);
        let mut state = wallet();
        state
            .apply_sync_update(core(1, vec![StoredTx::pending(fake.clone(), true, true)]))
            .unwrap();
        let mut state = roundtrip(&state);
        state.apply_sync_update(core(2, vec![real])).unwrap();
        let restored = roundtrip(&state);
        assert!(restored.transactions()[&fake.txid()].conflicted);
        assert_eq!(restored.utxos().len(), 1);
        assert_eq!(restored.utxos()[&first(&received(2))].value_sats, 100);
    }
}

#[test]
fn i7_a_value_exclusion_reopens_the_input_to_a_valid_rival() {
    let root = payment(&[prev(1)], MAX_MONEY, own(), 0);
    let child = payment(&[first(&root)], MAX_MONEY - 1, own(), 0);
    let rival = StoredTx::pending(received(1), false, false);
    let mut state = wallet();
    let batch = vec![
        pending(root),
        pending(child),
        rival,
        confirmed(received(2), 1),
    ];
    state.apply_sync_update(core(2, batch)).unwrap();
    let loaded = roundtrip(&state);
    assert_eq!(loaded.balance().confirmed_sats, 100);
    assert_eq!(loaded.balance().untrusted_pending_sats, 100);
    assert_eq!(
        loaded
            .transactions()
            .values()
            .filter(|s| s.conflicted)
            .count(),
        2
    );
}

#[test]
fn i8_report_eviction_of_an_excess_claim() {
    let fake = payment(&[prev(1)], MAX_MONEY, own(), 0);
    let mut state = wallet();
    let update = limited(vec![confirmed(received(2), 1), pending(fake)]);
    let report = state.apply_sync_update(update).unwrap();
    assert_eq!(
        report.warnings,
        [SyncWarning::EvictedUntrusted { count: 1 }]
    );
    assert_eq!(roundtrip(&state).balance().confirmed_sats, 100);
}

#[test]
fn i7_impossible_confirmed_value_still_fails_closed() {
    let mut state = wallet();
    let tx = payment(&[prev(1)], MAX_MONEY, own(), 0);
    let update = core(2, vec![confirmed(received(2), 1), confirmed(tx, 2)]);
    assert_eq!(
        state.apply_sync_update(update),
        Err(WalletError::AmountOutOfRange)
    );
    assert!(state.txs().is_empty());
}

#[test]
fn i7_excluding_a_large_child_keeps_a_valid_parent() {
    let parent = received(1);
    let fake = payment(&[first(&parent), prev(3)], MAX_MONEY, own(), 0);
    let mut state = wallet();
    let batch = vec![
        pending(parent.clone()),
        pending(fake.clone()),
        confirmed(received(2), 1),
    ];
    state.apply_sync_update(core(2, batch)).unwrap();
    let loaded = roundtrip(&state);
    assert!(loaded.transactions()[&fake.txid()].conflicted);
    assert!(!loaded.transactions()[&parent.txid()].conflicted);
    assert_eq!(loaded.balance().untrusted_pending_sats, 100);
}

#[test]
fn i8_recheck_the_budget_after_a_wallet_spend_loses_live_status() {
    let parent = received(1);
    let fake = payment(&[first(&parent), prev(3)], MAX_MONEY, own(), 0);
    let mut state = wallet();
    let batch = vec![
        confirmed(parent, 1),
        pending(fake.clone()),
        confirmed(received(2), 1),
    ];
    let report = state.apply_sync_update(limited(batch)).unwrap();
    assert_eq!(
        report.warnings,
        [SyncWarning::EvictedUntrusted { count: 1 }]
    );
    assert!(!roundtrip(&state).txs().contains_key(&fake.txid()));
}

#[test]
fn i8_a_broadcast_loser_with_no_change_keeps_its_wallet_reference() {
    let parent = received(1);
    let loser = payment(&[first(&parent), prev(3)], 80, ScriptBuf::new(), 0);
    let mut state = wallet();
    let batch = vec![
        pending(parent.clone()),
        StoredTx::pending(loser.clone(), false, false),
        pending(received(3)),
    ];
    let mut update = limited(batch);
    update.broadcast_txids.insert(loser.txid());
    state.apply_sync_update(update).unwrap();
    let loaded = roundtrip(&state);
    assert!(loaded.txs().contains_key(&parent.txid()));
    assert_eq!(loaded.transactions()[&loser.txid()].spent_sats, 100);
    assert!(!loaded.transactions()[&loser.txid()].conflicted);
}
