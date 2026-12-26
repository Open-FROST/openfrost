use bitcoin::hashes::Hash;
use bitcoin::OutPoint;

use super::fixtures::*;
use crate::*;

#[test]
fn i3_core_reserves_coinbase_position_even_without_an_index() {
    let rewards = [50, 60].map(|n| confirmed(payment(&[OutPoint::null()], n, own(), 0), 1));
    let update = core(COINBASE_MATURITY, rewards.into());
    assert_eq!(
        wallet().apply_sync_update(update),
        Err(WalletError::InvalidTransaction)
    );
}

#[test]
fn i3_same_block_parent_must_precede_its_child() {
    let headers = chain(1, 1);
    let parent = received(1);
    let child = payment(&[first(&parent)], 90, own(), 0);
    for tx_index in [1, 3] {
        let mut spend = proved(child.clone(), &headers, 1);
        spend.anchor.as_mut().unwrap().provenance = AnchorProvenance::SpvVerified { tx_index };
        let entries = vec![spend, proved(parent.clone(), &headers, 1)];
        let result = wallet().apply_sync_update(SyncUpdate::headers(headers.clone(), 1, entries));
        if tx_index == 1 {
            assert_eq!(result, Err(WalletError::InvalidTransaction));
        } else {
            result.unwrap();
        }
    }
}

#[test]
fn i3_same_anchor_cannot_replace_the_witness() {
    let mut state = wallet();
    let original = payment(&[prev(1)], 100, own(), 1);
    let inflated = payment(&[prev(1)], 100, own(), MIB);
    assert_eq!(original.txid(), inflated.txid());
    state
        .apply_sync_update(core(1, vec![confirmed(original.clone(), 1)]))
        .unwrap();
    state
        .apply_sync_update(core(2, vec![confirmed(inflated, 1)]))
        .unwrap();
    assert_eq!(
        roundtrip(&state).txs()[&original.txid()].verified(),
        &original
    );
}

#[test]
fn i3_only_the_first_anchor_can_replace_pending_bytes() {
    const OVERSIZED: usize = 7 * MIB / 2;
    let mut state = wallet();
    let orig = payment(&[prev(1)], 100, own(), 100);
    let big = payment(&[prev(1)], 100, own(), OVERSIZED);
    let mined = payment(&[prev(1)], 100, own(), 200);
    let id = orig.txid();
    assert_eq!((big.txid(), mined.txid()), (id, id));
    let push = |s: &mut WalletState, h, tx| s.apply_sync_update(core(h, vec![tx])).unwrap();
    push(&mut state, 1, pending(orig.clone()));
    let report = push(&mut state, 2, StoredTx::conflicted(big.clone()));
    assert!(report.warnings.is_empty());
    let mut loaded = roundtrip(&state);
    assert_eq!(loaded.txs()[&id], StoredTx::conflicted(orig.clone()));
    push(&mut loaded, 3, pending(big));
    assert_eq!(loaded.txs()[&id], pending(orig.clone()));
    push(&mut loaded, 4, confirmed(mined.clone(), 4));
    push(&mut loaded, 5, confirmed(orig, 4));
    assert_eq!(roundtrip(&loaded).txs()[&id].verified(), &mined);
}

#[test]
fn i4_core_at_the_header_tip_still_drops_the_suffix_before_sizing() {
    let mut state = wallet();
    let headers = chain(2 * DIFFICULTY_INTERVAL, 1);
    let tip = headers.tip();
    state
        .apply_sync_update(SyncUpdate::headers(headers, 1, vec![]))
        .unwrap();
    let cp = state.header_chain().checkpoint();
    let size = state.to_snapshot_bytes().len();
    state
        .apply_sync_update(SyncUpdate::core(tip, vec![]))
        .unwrap();
    assert_eq!(state.header_chain().tip().0, cp.height());
    assert_eq!(state.header_chain().checkpoint(), cp);
    assert_eq!(
        size - state.to_snapshot_bytes().len(),
        DIFFICULTY_INTERVAL as usize * bitcoin::block::Header::SIZE
    );
    assert_eq!(roundtrip(&state).tip(), tip);
}

#[test]
fn i1_restore_rejects_a_partial_suffix_below_a_different_tip() {
    let mut state = wallet();
    state
        .apply_sync_update(SyncUpdate::headers(chain(3, 1), 1, vec![]))
        .unwrap();
    let mut bytes = state.to_snapshot_bytes();
    let old = state.tip().1.to_byte_array();
    let at = bytes.windows(old.len()).position(|b| b == old).unwrap();
    let (height, hash) = chain(5, 2).tip();
    bytes[at - size_of::<u64>()..at].copy_from_slice(&height.to_le_bytes());
    bytes[at..at + old.len()].copy_from_slice(hash.as_byte_array());
    assert_eq!(
        WalletState::from_snapshot_bytes(&bytes, NET).unwrap_err(),
        WalletError::InvalidSnapshot
    );
}

fn reward(value: u64) -> VerifiedTx {
    payment(&[OutPoint::null()], value, own(), 0)
}

#[test]
fn i3_one_block_hash_cannot_pay_two_coinbases_at_different_heights() {
    let entries = vec![
        confirmed(reward(50), 1),
        StoredTx::core_confirmed(reward(60), 2, hash(1)),
    ];
    let mut state = wallet();
    let before = state.to_snapshot_bytes();
    assert_eq!(
        state.apply_sync_update(core(COINBASE_MATURITY + 1, entries)),
        Err(WalletError::InvalidTransaction)
    );
    assert_eq!(state.to_snapshot_bytes(), before);
}

#[test]
fn i1_restore_rejects_one_block_hash_at_different_heights() {
    let mut state = wallet();
    let entries = vec![confirmed(reward(50), 1), confirmed(reward(60), 2)];
    state
        .apply_sync_update(core(COINBASE_MATURITY + 1, entries))
        .unwrap();
    let mut bytes = roundtrip(&state).to_snapshot_bytes();
    let old = hash(2).to_byte_array();
    let at = bytes.windows(old.len()).rposition(|w| w == old).unwrap();
    bytes[at..at + old.len()].copy_from_slice(hash(1).as_byte_array());
    assert_eq!(
        WalletState::from_snapshot_bytes(&bytes, NET).unwrap_err(),
        WalletError::InvalidTransaction
    );
}

#[test]
fn i3_one_block_hash_cannot_reappear_in_a_later_tip_or_anchor() {
    let mut state = wallet();
    state
        .apply_sync_update(core(2, vec![confirmed(received(1), 1)]))
        .unwrap();
    let before = state.to_snapshot_bytes();
    for update in [
        SyncUpdate::core((3, hash(1)), vec![]),
        core(3, vec![StoredTx::core_confirmed(received(2), 2, hash(1))]),
        core(3, vec![StoredTx::core_confirmed(received(3), 2, hash(3))]),
    ] {
        assert_eq!(
            state.apply_sync_update(update),
            Err(WalletError::InvalidTransaction)
        );
        assert_eq!(state.to_snapshot_bytes(), before);
    }
}

#[test]
fn i3_one_block_hash_in_retained_headers_cannot_move_to_another_height() {
    let headers = chain(3, 1);
    let mut state = wallet();
    state
        .apply_sync_update(SyncUpdate::headers(headers.clone(), 2, vec![]))
        .unwrap();
    let before = state.to_snapshot_bytes();
    for height in [0, 1, 3] {
        let known = headers.hash_at(height).unwrap();
        let tx = StoredTx::core_confirmed(received(1), 4, known);
        assert_eq!(
            state.apply_sync_update(core(5, vec![tx])),
            Err(WalletError::InvalidTransaction)
        );
        assert_eq!(
            state.apply_sync_update(SyncUpdate::core((5, known), vec![])),
            Err(WalletError::InvalidSnapshot)
        );
        assert_eq!(state.to_snapshot_bytes(), before);
    }
}

#[test]
fn i4_compaction_refuses_a_floor_off_a_period_boundary_or_above_the_tip() {
    let headers = chain(2 * DIFFICULTY_INTERVAL, 1);
    for floor in [
        1,
        DIFFICULTY_INTERVAL + 1,
        3 * DIFFICULTY_INTERVAL,
        u64::MAX,
    ] {
        let mut chain = headers.clone();
        assert_eq!(chain.compact(1, floor), Err(WalletError::InvalidCheckpoint));
        assert_eq!(chain, headers);
    }
    let mut chain = headers.clone();
    chain.compact(1, headers.tip().0).unwrap();
    assert_eq!(chain.checkpoint().height(), headers.tip().0);
}
