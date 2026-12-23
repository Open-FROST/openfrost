use super::fixtures::*;
use crate::*;

fn mixed_block(entries: Vec<(VerifiedTx, Option<u64>)>) -> Result<WalletState, WalletError> {
    let headers = chain(1, 1);
    let mut state = wallet();
    let tip = headers.tip();
    let core = entries
        .iter()
        .map(|(tx, _)| StoredTx::core_confirmed(tx.clone(), tip.0, tip.1))
        .collect();
    state.apply_sync_update(SyncUpdate::core(tip, core))?;
    let before = state.to_snapshot_bytes();
    let proofs = entries
        .into_iter()
        .filter_map(|(tx, index)| {
            let tx_index = index?;
            let mut entry = proved(tx, &headers, 1);
            entry.anchor.as_mut().unwrap().provenance = AnchorProvenance::SpvVerified { tx_index };
            Some(entry)
        })
        .collect();
    if let Err(err) = state.apply_sync_update(SyncUpdate::headers(headers, 1, proofs)) {
        assert_eq!(state.to_snapshot_bytes(), before);
        return Err(err);
    }
    Ok(roundtrip(&state))
}

#[test]
fn i3_mixed_block_needs_room_for_the_core_parent_after_coinbase() {
    let parent = received(1);
    let child = payment(&[first(&parent)], 90, own(), 0);
    let entries = vec![(child, Some(1)), (parent, None)];
    assert_eq!(
        mixed_block(entries).unwrap_err(),
        WalletError::InvalidTransaction
    );
}

#[test]
fn i3_mixed_block_propagates_a_known_position_through_an_unknown_middle() {
    let parent = received(1);
    let middle = payment(&[first(&parent)], 90, own(), 0);
    let child = payment(&[first(&middle)], 80, own(), 0);
    let at = |index| {
        mixed_block(vec![
            (child.clone(), Some(index)),
            (middle.clone(), None),
            (parent.clone(), Some(3)),
        ])
    };
    for index in [2, 4] {
        assert_eq!(at(index).unwrap_err(), WalletError::InvalidTransaction);
    }
    let restored = at(5).unwrap();
    assert_eq!(restored.balance().confirmed_sats, 80);
    assert_eq!(restored.txs().len(), 3);
}

#[test]
fn i3_mixed_block_reserves_distinct_slots_for_two_unproved_parents() {
    let parents = [received(1), received(2)];
    let child = payment(&parents.each_ref().map(first), 190, own(), 0);
    let entries = vec![
        (parents[0].clone(), None),
        (parents[1].clone(), None),
        (child, Some(2)),
    ];
    assert_eq!(
        mixed_block(entries).unwrap_err(),
        WalletError::InvalidTransaction
    );
}

#[test]
fn i3_mixed_block_allows_gaps_but_cannot_reuse_a_proved_position() {
    let parent = received(1);
    let child = payment(&[first(&parent)], 90, own(), 0);
    let at = |index| {
        mixed_block(vec![
            (child.clone(), Some(3)),
            (parent.clone(), None),
            (received(2), Some(1)),
            (received(3), Some(index)),
        ])
    };
    assert_eq!(at(2).unwrap_err(), WalletError::InvalidTransaction);
    assert_eq!(at(4).unwrap().balance().confirmed_sats, 290);
}

#[test]
fn i3_mixed_block_rejects_position_overflow_without_scanning_the_gap() {
    let parent = received(1);
    let child = payment(&[first(&parent)], 90, own(), 0);
    let entries = vec![(parent, Some(u64::MAX)), (child, None)];
    assert_eq!(
        mixed_block(entries).unwrap_err(),
        WalletError::InvalidTransaction
    );
}
