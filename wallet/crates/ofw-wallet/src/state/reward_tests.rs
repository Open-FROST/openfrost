use bitcoin::OutPoint;

use crate::sync::fixtures::*;
use crate::*;

fn rewards(count: u64, latest: u64) -> SyncUpdate {
    let height = COINBASE_MATURITY + latest;
    let mut entries = Vec::new();
    for amount in 1..=count {
        let parent = payment(&[OutPoint::null()], amount, own(), 0);
        let spend = payment(&[first(&parent)], amount, own(), 0);
        entries.extend([pending(parent), confirmed(spend, height)]);
    }
    core(height, entries)
}

#[test]
fn implied_rewards_cannot_share_position_zero() {
    for update in [rewards(2, 0), rewards(3, 1)] {
        let mut state = wallet();
        assert_eq!(
            state.apply_sync_update(update),
            Err(WalletError::InvalidTransaction)
        );
        assert!(state.txs().is_empty());
    }
}

#[test]
fn an_anchored_reward_also_uses_a_slot_before_the_deadline() {
    let mut update = rewards(2, 1);
    update
        .txs
        .push(confirmed(payment(&[OutPoint::null()], 3, own(), 0), 1));
    assert_eq!(
        wallet().apply_sync_update(update),
        Err(WalletError::InvalidTransaction)
    );
}

#[test]
fn distinct_blocks_can_satisfy_the_same_maturity_deadline() {
    let mut state = wallet();
    state.apply_sync_update(rewards(2, 2)).unwrap();
    let restored = roundtrip(&state);
    assert_eq!(restored.balance().confirmed_sats, 3);
    for record in restored
        .txs()
        .values()
        .filter(|tx| tx.verified().is_coinbase())
    {
        assert!(record.anchor().is_none());
    }
}

#[test]
fn genesis_is_not_a_free_reward_block() {
    for (count, latest) in [(1, 0), (2, 1)] {
        let mut state = wallet();
        assert_eq!(
            state.apply_sync_update(rewards(count, latest)),
            Err(WalletError::InvalidTransaction)
        );
        assert!(state.txs().is_empty());
        state.apply_sync_update(rewards(count, latest + 1)).unwrap();
        roundtrip(&state);
    }
}

#[test]
fn restore_checks_implied_reward_slots_before_building_balances() {
    let update = rewards(2, 1);
    let mut state = wallet();
    state.tip = update.tip;
    for record in update.txs {
        state.txs.insert(record.verified().txid(), record);
    }
    state.expand_scripts().unwrap();
    let bytes = state.to_snapshot_bytes();
    assert_eq!(
        WalletState::from_snapshot_bytes(&bytes, NET).unwrap_err(),
        WalletError::InvalidTransaction
    );
}

// The implied reward matures one full interval after its earliest free block. That is
// block one, so its spend has to share the proved block with the last child.
fn forced_reward_spend(tx_index: u64) -> SyncUpdate {
    let height = COINBASE_MATURITY + 1;
    let headers = chain(height, 1);
    let implied = payment(&[OutPoint::null()], 100, own(), 0);
    let middle = payment(&[first(&implied)], 90, own(), 0);
    let child = payment(&[first(&middle)], 80, own(), 0);
    let mut end = proved(child, &headers, height);
    end.anchor.as_mut().unwrap().provenance = AnchorProvenance::SpvVerified { tx_index };
    let batch = vec![pending(implied), pending(middle), end];
    SyncUpdate::headers(headers, height, batch)
}

// An anchored reward in block one moves the earliest free block to the next one.
fn with_anchored_reward(mut update: SyncUpdate) -> SyncUpdate {
    let headers = update.headers.as_ref().unwrap();
    let mut reward = proved(payment(&[OutPoint::null()], 1, own(), 0), headers, 1);
    reward.anchor.as_mut().unwrap().provenance = AnchorProvenance::SpvVerified { tx_index: 0 };
    update.txs.push(reward);
    update
}

#[test]
fn a_reward_spend_waits_for_a_block_without_an_anchored_reward() {
    let mut state = wallet();
    for update in [
        forced_reward_spend(1),
        with_anchored_reward(forced_reward_spend(2)),
    ] {
        assert_eq!(
            state.apply_sync_update(update),
            Err(WalletError::InvalidTransaction)
        );
    }
    state.apply_sync_update(forced_reward_spend(2)).unwrap();
    assert_eq!(roundtrip(&state).balance().confirmed_sats, 80);
}

#[test]
fn an_anchored_reward_cannot_use_the_genesis_block() {
    let genesis = wallet().header_chain().checkpoint();
    assert_eq!(genesis.height(), 0);
    let reward = |height, hash| {
        let tx = payment(&[OutPoint::null()], 100, own(), 0);
        core(2, vec![StoredTx::core_confirmed(tx, height, hash)])
    };
    let mut state = wallet();
    assert_eq!(
        state.apply_sync_update(reward(0, genesis.hash())),
        Err(WalletError::InvalidTransaction)
    );
    assert!(state.txs().is_empty());
    state.apply_sync_update(reward(1, hash(1))).unwrap();
    roundtrip(&state);
}
