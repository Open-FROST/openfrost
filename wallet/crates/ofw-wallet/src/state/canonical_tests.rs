use bitcoin::{OutPoint, ScriptBuf};

use crate::sync::fixtures::*;
use crate::*;

fn trim(state: &mut WalletState, bytes: usize) -> usize {
    let mut update = core(3, vec![]);
    update.max_untrusted_bytes = bytes;
    let old = state.txs().len();
    let report = state.apply_sync_update(update).unwrap();
    let count = old - state.txs().len();
    let warnings = (count > 0).then_some(SyncWarning::EvictedUntrusted { count });
    assert_eq!(report.warnings, warnings.into_iter().collect::<Vec<_>>());
    count
}

#[test]
fn stronger_child_carries_both_parents_past_intermediate_rivals() {
    let parents = [received(1), received(2)];
    let child = payment(&parents.each_ref().map(first), 150, own(), 0);
    let entries = vec![
        pending(payment(&[prev(1)], 90, own(), 0)),
        pending(payment(&[prev(2)], 80, own(), 0)),
        StoredTx::pending(parents[0].clone(), false, false),
        StoredTx::pending(parents[1].clone(), false, false),
        StoredTx::pending(child.clone(), true, true),
    ];
    let mut state = wallet();
    state.apply_sync_update(core(3, entries)).unwrap();
    assert_eq!(roundtrip(&state).balance().untrusted_pending_sats, 150);
    assert!(!state.transactions()[&child.txid()].conflicted);
}

#[test]
fn confirmed_child_implies_its_unanchored_ancestors_at_the_earliest_bound() {
    let parent = received(1);
    let middle = payment(&[first(&parent)], 90, own(), 0);
    let child = payment(&[first(&middle)], 80, own(), 0);
    let mut state = wallet();
    state
        .apply_sync_update(core(3, vec![confirmed(child, 2)]))
        .unwrap();
    let batch = vec![
        pending(parent.clone()),
        pending(middle),
        pending(payment(&[prev(1)], 99, own(), 0)),
    ];
    state.apply_sync_update(core(3, batch)).unwrap();
    let loaded = roundtrip(&state);
    let summary = loaded.transactions()[&parent.txid()];
    assert!(summary.trusted && !summary.conflicted);
    assert_eq!(summary.confirmations, 2);
    assert_eq!(loaded.balance().confirmed_sats, 80);
    assert_eq!(trim(&mut state, 0), 1);
    assert_eq!(roundtrip(&state).txs().len(), 3);
}

#[test]
fn implied_coinbase_requires_room_for_maturity() {
    let reward = payment(&[OutPoint::null()], 100, own(), 0);
    let child = payment(&[first(&reward)], 90, own(), 0);
    let at = |height| {
        core(
            height,
            vec![pending(reward.clone()), confirmed(child.clone(), height)],
        )
    };
    let mut state = wallet();
    assert_eq!(
        state.apply_sync_update(at(COINBASE_MATURITY - 1)),
        Err(WalletError::InvalidTransaction)
    );
    state.apply_sync_update(at(COINBASE_MATURITY + 1)).unwrap();
    let loaded = roundtrip(&state);
    assert_eq!(
        loaded.transactions()[&reward.txid()].confirmations,
        COINBASE_MATURITY + 1
    );
    assert_eq!(loaded.balance().spendable_sats, 90);
}

#[test]
fn contradictory_implied_confirmations_fail_the_batch() {
    let parent = received(1);
    let rival = payment(&[prev(1)], 90, own(), 0);
    let child = payment(&[first(&parent)], 80, own(), 0);
    let mut state = wallet();
    let entries = vec![confirmed(rival, 1), pending(parent), confirmed(child, 2)];
    assert_eq!(
        state.apply_sync_update(core(3, entries)),
        Err(WalletError::InvalidTransaction)
    );
    assert!(state.txs().is_empty());
}

#[test]
fn confirmed_evidence_survives_eviction_of_the_last_wallet_descendant() {
    let foreign = payment(&[prev(1)], 100, ScriptBuf::new(), 0);
    let child = payment(&[first(&foreign)], 90, own(), 0);
    let mut state = wallet();
    let entries = vec![confirmed(foreign.clone(), 1), pending(child)];
    state.apply_sync_update(core(3, entries)).unwrap();
    assert_eq!(trim(&mut state, 0), 1);
    state.apply_sync_update(core(3, vec![])).unwrap();
    let restored = roundtrip(&state);
    assert!(restored.txs().contains_key(&foreign.txid()));
    assert!(restored.transactions().is_empty());
}

#[test]
fn eviction_removes_an_entire_losing_branch() {
    let parent = received(1);
    let child = (1..=100)
        .map(|n| payment(&[first(&parent)], n, own(), 0))
        .find(|c| parent.txid() < c.txid())
        .unwrap();
    let budget = child.raw_bytes().len();
    let mut state = wallet();
    let batch = vec![StoredTx::conflicted(parent), pending(child)];
    state.apply_sync_update(core(3, batch)).unwrap();
    assert_eq!(trim(&mut state, budget), 2);
    assert!(roundtrip(&state).txs().is_empty());
}

#[test]
fn removal_of_a_strong_child_restores_the_parents_own_rank() {
    let foreign = payment(&[prev(1)], 100, ScriptBuf::new(), 0);
    let rival = received(1);
    let child = (1..=100)
        .map(|n| payment(&[first(&foreign)], n, own(), 0))
        .find(|c| c.txid() < foreign.txid() && c.txid() < rival.txid())
        .unwrap();
    let budget = foreign.raw_bytes().len() + rival.raw_bytes().len();
    let mut state = wallet();
    let entries = vec![
        StoredTx::pending(foreign.clone(), false, false),
        pending(rival.clone()),
        StoredTx::pending(child, true, true),
    ];
    state.apply_sync_update(core(3, entries)).unwrap();
    assert!(state.transactions()[&rival.txid()].conflicted);
    assert_eq!(trim(&mut state, budget), 1);
    let loaded = roundtrip(&state);
    assert!(loaded.txs().contains_key(&foreign.txid()));
    assert_eq!(loaded.txs()[&rival.txid()], pending(rival.clone()));
    assert!(!loaded.transactions()[&rival.txid()].conflicted);
}

#[test]
fn a_protected_losing_spend_keeps_its_funding_even_with_change() {
    let funding = received(1);
    let loser = payment(&[first(&funding), prev(2)], 80, own(), 0);
    let mut state = wallet();
    let mut update = core(
        3,
        vec![
            pending(funding.clone()),
            pending(received(2)),
            StoredTx::pending(loser.clone(), false, false),
        ],
    );
    update.broadcast_txids.insert(loser.txid());
    update.max_untrusted_bytes = 0;
    state.apply_sync_update(update).unwrap();
    let loaded = roundtrip(&state);
    assert!(loaded.txs().contains_key(&funding.txid()));
    assert_eq!(loaded.transactions()[&loser.txid()].spent_sats, 100);
    assert!(!loaded.transactions()[&loser.txid()].conflicted);
    assert_eq!(loaded.balance().untrusted_pending_sats, 80);
}

#[test]
fn value_exclusions_are_recomputed_from_the_remaining_evidence() {
    let large = payment(&[prev(1)], MAX_MONEY, own(), 0);
    let small = received(2);
    let mut state = wallet();
    state
        .apply_sync_update(core(
            3,
            vec![pending(large.clone()), pending(small.clone())],
        ))
        .unwrap();
    let mut restored = roundtrip(&state);
    assert!(restored.transactions()[&large.txid()].conflicted);
    assert!(!restored.txs()[&large.txid()].server_conflicted());
    restored
        .apply_sync_update(core(3, vec![StoredTx::conflicted(small)]))
        .unwrap();
    assert_eq!(
        roundtrip(&restored).balance().untrusted_pending_sats,
        MAX_MONEY
    );
}

#[test]
fn a_protected_receipt_is_reconsidered_after_its_support_is_evicted() {
    let large = payment(&[prev(1)], MAX_MONEY, own(), 0);
    let small = received(2);
    let mut state = wallet();
    let mut update = core(3, vec![pending(large.clone()), pending(small)]);
    update.broadcast_txids.insert(large.txid());
    update.max_untrusted_bytes = 0;
    state.apply_sync_update(update).unwrap();
    let restored = roundtrip(&state);
    assert!(!restored.transactions()[&large.txid()].conflicted);
    assert_eq!(restored.balance().untrusted_pending_sats, MAX_MONEY);
}

#[test]
fn eviction_can_remove_an_exclusion_and_its_support_together() {
    let large = payment(&[prev(1)], MAX_MONEY, own(), 0);
    let small = (2..=u8::MAX)
        .map(received)
        .find(|tx| tx.txid() < large.txid())
        .unwrap();
    let mut state = wallet();
    state
        .apply_sync_update(core(3, vec![pending(large), pending(small)]))
        .unwrap();
    assert_eq!(trim(&mut state, 0), 2);
    assert!(state.txs().is_empty());
}

#[test]
fn a_forced_same_block_implied_parent_needs_a_free_position() {
    let headers = chain(3, 1);
    let root = received(1);
    let middle = payment(&[first(&root)], 90, own(), 0);
    let child = payment(&[first(&middle)], 80, own(), 0);
    let at = |height, tx_index| {
        let mut end = proved(child.clone(), &headers, 3);
        end.anchor.as_mut().unwrap().provenance = AnchorProvenance::SpvVerified { tx_index };
        let batch = vec![
            end,
            pending(middle.clone()),
            proved(root.clone(), &headers, height),
        ];
        SyncUpdate::headers(headers.clone(), 3, batch)
    };
    let mut state = wallet();
    assert_eq!(
        state.apply_sync_update(at(3, 3)),
        Err(WalletError::InvalidTransaction)
    );
    wallet().apply_sync_update(at(2, 1)).unwrap();
    state.apply_sync_update(at(3, 4)).unwrap();
    assert_eq!(roundtrip(&state).balance().confirmed_sats, 80);
}

#[test]
fn a_record_keeps_its_own_first_reason_whatever_the_txid_order() {
    let parent = received(1);
    let spend = |n| payment(&[first(&parent)], n, own(), 0);
    let before = (1..=100).map(spend).find(|c| c.txid() < parent.txid());
    let after = (1..=100).map(spend).find(|c| c.txid() > parent.txid());
    for child in [before.unwrap(), after.unwrap()] {
        let id = child.txid();
        let mut record = StoredTx::conflicted(child);
        for reason in [
            NonCanonicalReason::ServerConflicted,
            NonCanonicalReason::Disproved,
        ] {
            let batch = vec![StoredTx::conflicted(parent.clone()), record.clone()];
            let mut state = wallet();
            state.apply_sync_update(core(1, batch)).unwrap();
            assert_eq!(roundtrip(&state).transactions()[&id].reason, Some(reason));
            record.disproved = true;
        }
    }
}

#[test]
fn the_value_fallback_charges_every_rival_and_stays_under_the_limit() {
    const ROOM: u64 = 200;
    let base = payment(&[prev(1)], MAX_MONEY - ROOM, own(), 0);
    let rival = |value| payment(&[prev(2)], value, own(), 0);
    let independent = payment(&[prev(3)], ROOM - 90, own(), 0);
    let batch = vec![
        confirmed(base, 1),
        pending(rival(500)),
        pending(rival(600)),
        StoredTx::pending(rival(80), false, false),
        StoredTx::pending(rival(90), false, false),
        pending(independent.clone()),
    ];
    let mut state = wallet();
    state.apply_sync_update(core(2, batch)).unwrap();
    let loaded = roundtrip(&state);
    // Only one of the two small rivals wins, but together they used the room.
    assert_eq!(
        loaded.transactions()[&independent.txid()].reason,
        Some(NonCanonicalReason::Excluded)
    );
    assert!([80, 90].contains(&loaded.balance().untrusted_pending_sats));
}
