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
