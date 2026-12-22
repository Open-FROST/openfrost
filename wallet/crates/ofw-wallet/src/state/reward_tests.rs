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
fn restore_checks_implied_reward_slots_before_building_balances() {
    let update = rewards(3, 1);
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
