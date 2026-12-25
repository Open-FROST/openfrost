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

#[test]
fn a_local_broadcast_does_not_pin_an_unverified_foreign_chain() {
    let first_tx = payment(&[prev(1)], 100, ScriptBuf::new(), 0);
    let second = payment(&[first(&first_tx)], 99, ScriptBuf::new(), 0);
    let spend = payment(&[first(&second)], 90, own(), 0);
    let mut update = core(
        1,
        vec![pending(first_tx), pending(second), pending(spend.clone())],
    );
    update.broadcast_txids.insert(spend.txid());
    let mut state = wallet();
    trim(&mut state, update, 2);
    assert_eq!(state.txs()[&spend.txid()], pending(spend));
    assert_eq!(state.balance().untrusted_pending_sats, 90);
}

#[test]
fn an_address_label_does_not_pin_server_supplied_pairs() {
    let mut state = wallet();
    let address = state
        .derivation()
        .address_at(KeychainKind::External, 0)
        .unwrap();
    let mut labels = state.labels().clone();
    labels
        .set_label(Bip329Type::Addr, &address.to_string(), None, "rent")
        .unwrap();
    state.replace_labels(labels.clone()).unwrap();
    let receipt = received(1);
    let spend = payment(&[first(&receipt)], 90, own(), 0);
    trim(
        &mut state,
        core(1, vec![pending(receipt), pending(spend)]),
        2,
    );
    assert_eq!(state.labels(), &labels);
    assert!(state.txs().is_empty());
}

#[test]
fn spend_the_budget_on_address_labeled_receipts_before_other_candidates() {
    let mut state = wallet();
    let address = state
        .derivation()
        .address_at(KeychainKind::External, 0)
        .unwrap();
    let mut labels = state.labels().clone();
    labels
        .set_label(Bip329Type::Addr, &address.to_string(), None, "rent")
        .unwrap();
    state.replace_labels(labels).unwrap();
    let receipt = received(1);
    let foreign = (1..=100)
        .map(|n| payment(&[prev(1)], n, ScriptBuf::new(), 0))
        .find(|tx| tx.txid() > receipt.txid())
        .unwrap();
    let mut update = core(1, vec![pending(receipt.clone()), pending(foreign)]);
    update.max_untrusted_bytes = receipt.raw_bytes().len();
    state.apply_sync_update(update).unwrap();
    let loaded = roundtrip(&state);
    assert_eq!(loaded.txs().len(), 1);
    assert!(loaded.txs().contains_key(&receipt.txid()));
}

const OVERSIZED: usize = 7 * MIB / 2;

#[test]
fn i8_untrusted_spends_cannot_fill_the_snapshot() {
    let mut state = wallet();
    let mut entries = Vec::new();
    for tag in 1..=5 {
        let coin = received(tag);
        let spend = payment(&[first(&coin)], 90, own(), OVERSIZED);
        entries.extend([confirmed(coin, 1), pending(spend)]);
    }
    let mut update = core(2, entries);
    update.max_untrusted_bytes = usize::MAX;
    let report = state.apply_sync_update(update).unwrap();
    assert_eq!(
        report.warnings,
        [SyncWarning::EvictedUntrusted { count: 1 }]
    );
    assert_eq!(roundtrip(&state).balance().confirmed_sats, 100);
    trim(&mut state, core(3, vec![]), 4);
    assert_eq!(state.balance().confirmed_sats, 500);
}

#[test]
fn i8_spend_the_budget_on_small_live_spends_first() {
    let small_coin = received(1);
    let large_coin = received(2);
    let small = payment(&[first(&small_coin)], 90, own(), 0);
    let large = (1..=100)
        .map(|n| payment(&[first(&large_coin)], n, ScriptBuf::new(), 256))
        .find(|tx| tx.txid() > small.txid())
        .unwrap();
    let entries = vec![
        confirmed(small_coin, 1),
        confirmed(large_coin, 1),
        pending(small.clone()),
        pending(large.clone()),
    ];
    let mut update = core(2, entries);
    update.max_untrusted_bytes = large.raw_bytes().len();
    let mut state = wallet();
    state.apply_sync_update(update).unwrap();
    let loaded = roundtrip(&state);
    assert!(loaded.txs().contains_key(&small.txid()));
    assert!(!loaded.txs().contains_key(&large.txid()));
}

#[test]
fn i8_a_live_spend_outlasts_a_payment_to_a_labeled_address() {
    let mut state = wallet();
    let address = state
        .derivation()
        .address_at(KeychainKind::External, 0)
        .unwrap();
    let mut labels = LabelStore::new(NET);
    labels
        .set_label(Bip329Type::Addr, &address.to_string(), None, "rent")
        .unwrap();
    state.replace_labels(labels).unwrap();
    let coin = received(1);
    let receipt = received(2);
    let spend = (1..=100)
        .map(|n| payment(&[first(&coin)], n, ScriptBuf::new(), 64))
        .find(|tx| tx.txid() < receipt.txid())
        .unwrap();
    let entries = vec![
        confirmed(coin, 1),
        pending(receipt.clone()),
        pending(spend.clone()),
    ];
    let mut update = core(2, entries);
    update.max_untrusted_bytes = spend.raw_bytes().len();
    state.apply_sync_update(update).unwrap();
    assert!(state.txs().contains_key(&spend.txid()));
    assert!(!state.txs().contains_key(&receipt.txid()));
    trim(&mut state, core(3, vec![]), 1);
}
