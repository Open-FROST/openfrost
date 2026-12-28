use super::{fixtures::*, mock::FaultCoreClient, sweep::check_sweep};
use crate::{convert, CoreLimits, CoreSync, SyncError};
use bitcoin::OutPoint;
use ofw_core_rpc::TxCategory;
use ofw_wallet::{
    Balance, StoredTx, SyncUpdate, SyncWarning, WalletState, COINBASE_MATURITY,
    DEFAULT_MAX_UNTRUSTED_BYTES,
};

const OLD_TIP: u8 = 6;
pub(super) const COMMON: u8 = 2;
pub(super) const BRANCH: u8 = 10;

pub(super) fn branch(height: u8) -> FaultCoreClient {
    let mut c = client(height);
    for h in COMMON + 1..=height {
        c.hashes
            .insert(h.into(), convert::rpc_hash(hash(BRANCH + h)));
    }
    c.info.best_block_hash = c.hashes[&height.into()];
    c
}

fn payments(height: u8) -> Run {
    let mut r = Run::new(wallet(), client(OLD_TIP));
    let [kept, moved, pending, replaced, missing] = [1, 2, 3, 4, 5].map(received);
    r.sync.backend.add(&kept, Some((2, hash(2))));
    for tx in [&moved, &pending, &replaced, &missing] {
        r.sync.backend.add(tx, Some((4, hash(4))));
    }
    r.sync().unwrap();
    assert_eq!(r.live.balance().confirmed_sats, 500);
    let mut c = branch(height);
    c.add(&kept, Some((2, hash(2))));
    c.add(&moved, Some((3, hash(BRANCH + 3))));
    c.add(&pending, None);
    c.unspent(&pending);
    let loser = c.add(&replaced, None);
    let rival = payment(&[prev(4)], 90, own(), 0);
    let winner = c.add(&rival, Some((3, hash(BRANCH + 3))));
    c.raw.get_mut(&loser).unwrap().wallet_conflicts.push(winner);
    r.sync.backend = c;
    r
}

fn check_payments(mut r: Run, height: u8) {
    r.sync().unwrap();
    assert_eq!(r.live.tip(), (height.into(), hash(BRANCH + height)));
    let txs = r.live.txs();
    let [kept, moved, pending, replaced, missing] = [1, 2, 3, 4, 5].map(received);
    assert_eq!(
        txs[&kept.txid()],
        StoredTx::core_confirmed(kept, 2, hash(2))
    );
    assert_eq!(
        txs[&moved.txid()],
        StoredTx::core_confirmed(moved, 3, hash(BRANCH + 3))
    );
    assert_eq!(
        txs[&pending.txid()],
        StoredTx::pending(pending, true, false)
    );
    assert_eq!(txs[&replaced.txid()], StoredTx::conflicted(replaced));
    assert_eq!(txs[&missing.txid()], StoredTx::conflicted(missing));
    assert_eq!(r.live.balance().confirmed_sats, 290);
    assert_eq!(r.live.balance().untrusted_pending_sats, 100);
    assert_eq!(r.live.to_snapshot_bytes(), r.store.0);
    roundtrip(&r.live);
}

#[test]
fn c5_longer_fork_after_restart() {
    let mut r = payments(7);
    r.sync = CoreSync::new(r.sync.backend);
    check_payments(r, 7);
}

#[test]
fn c5_level_fork() {
    check_payments(payments(OLD_TIP), OLD_TIP);
}

#[test]
fn c5_lower_fork() {
    check_payments(payments(5), 5);
}

#[test]
fn i5_sweep_disconnected_payments() {
    check_sweep(|| payments(7));
}

#[test]
fn c1_restart_refuses_lower_and_level_forks_until_higher() {
    let mut r = payments(5);
    let before = r.store.0.clone();
    r.live = WalletState::from_snapshot_bytes(&before, NET).unwrap();
    r.sync = CoreSync::new(r.sync.backend);
    for height in [5, OLD_TIP] {
        r.sync.backend = payments(height).sync.backend;
        assert!(matches!(r.sync(), Err(SyncError::InsufficientChainWork)));
        r.unchanged(&before);
        assert_eq!(r.sync.session().last_tip(), None);
    }
    r.sync.backend = payments(7).sync.backend;
    check_payments(r, 7);
}

#[test]
fn c1_stale_session_tip_cannot_authorize_rollback() {
    let mut r = payments(5);
    r.live
        .apply_sync_update(SyncUpdate::core((7, hash(7)), vec![]))
        .unwrap();
    r.store.0 = r.live.to_snapshot_bytes();
    let before = r.store.0.clone();
    assert!(matches!(r.sync(), Err(SyncError::InsufficientChainWork)));
    r.unchanged(&before);
}

#[test]
fn c1_counts_distinct_reachable_blocks_before_discovery() {
    let mut r = payments(3);
    let before = r.store.0.clone();
    let limits = CoreLimits {
        max_rpc_calls_per_sync: 3,
        ..Default::default()
    };
    assert!(matches!(
        r.sync.sync(&mut r.live, &mut r.store, &limits),
        Err(SyncError::SyncIncomplete)
    ));
    assert_eq!(r.sync.backend.hash_calls, [0, 2]);
    assert!(!r.sync.backend.calls.contains(&"rpc.ensure_watch_wallet"));
    r.unchanged(&before);
    r.sync.backend.hash_calls.clear();
    check_payments(r, 3);
}

#[test]
fn c1_reuses_active_hashes_for_shared_blocks_and_fresh_payments() {
    let mut r = payments(7);
    r.sync().unwrap();
    r.sync.backend.hash_calls.sort_unstable();
    assert_eq!(r.sync.backend.hash_calls, [0, 2, 3, 4, 6]);
}

#[test]
fn c1_refuses_a_mismatch_below_a_higher_match() {
    let mut r = payments(7);
    let before = r.store.0.clone();
    r.sync.backend.hashes.insert(4, convert::rpc_hash(hash(4)));
    r.sync.backend.hashes.insert(2, convert::rpc_hash(hash(20)));
    r.sync.backend.entries.clear();
    r.sync.backend.unspent.clear();
    r.sync.backend.info.pruned = true;
    r.sync.backend.info.prune_height = Some(5);
    assert!(r.sync().is_err());
    r.unchanged(&before);
}

#[test]
fn c5_refuses_omission_or_change_at_common_height() {
    for new in [None, Some(None), Some(Some((3, hash(BRANCH + 3))))] {
        let mut r = payments(7);
        let before = r.store.0.clone();
        let mut c = branch(7);
        if let Some(anchor) = new {
            c.add(&received(1), anchor);
        }
        r.sync.backend = c;
        assert!(r.sync().is_err());
        r.unchanged(&before);
    }
}

#[test]
fn c3_discards_a_fork_that_changes_during_the_scan() {
    let mut r = payments(7);
    let mut first = branch(7);
    first.add(&received(1), Some((2, hash(2))));
    first.add(&received(2), Some((3, hash(BRANCH + 3))));
    let mut second = branch(8);
    second.hashes.insert(3, convert::rpc_hash(hash(30)));
    second.add(&received(1), Some((2, hash(2))));
    second.add(&received(2), Some((3, hash(30))));
    first.fork_after_transaction = Some(Box::new(second));
    r.sync.backend = first;
    r.sync().unwrap();
    assert_eq!(r.live.tip(), (8, hash(BRANCH + 8)));
    assert_eq!(
        r.live.txs()[&received(2).txid()]
            .anchor()
            .unwrap()
            .block_hash,
        hash(30)
    );
    let calls = &r.sync.backend.calls;
    assert_eq!(
        calls.iter().filter(|&&c| c == "rpc.listsinceblock").count(),
        2
    );
    assert_eq!(calls.last(), Some(&"rpc.getblockchaininfo"));
    roundtrip(&r.live);
}

#[test]
fn c3_refuses_a_confirmation_outside_the_new_chain() {
    let mut r = Run::new(wallet(), client(OLD_TIP));
    r.sync().unwrap();
    r.sync.backend = branch(7);
    r.sync
        .backend
        .add(&received(2), Some((3, hash(BRANCH + 3))));
    let before = r.store.0.clone();
    r.sync.backend.hashes.insert(3, convert::rpc_hash(hash(30)));
    assert!(matches!(r.sync(), Err(SyncError::BackendFailed(_))));
    r.unchanged(&before);
}

#[test]
fn c3_rechecks_the_tip_even_after_a_consistent_read() {
    let mut r = payments(7);
    let mut first = branch(7);
    first.add(&received(1), Some((2, hash(2))));
    let mut second = branch(7);
    second.info.best_block_hash = convert::rpc_hash(hash(70));
    second.hashes.insert(7, second.info.best_block_hash);
    second.add(&received(1), Some((2, hash(2))));
    second.add(&received(5), None);
    second.unspent(&received(5));
    first.fork_after_transaction = Some(Box::new(second));
    r.sync.backend = first;
    r.sync().unwrap();
    assert_eq!(r.live.tip(), (7, hash(70)));
    assert!(r.live.txs()[&received(5).txid()].active_mempool());
    assert_eq!(
        r.sync
            .backend
            .hash_calls
            .iter()
            .filter(|&&h| h == 4)
            .count(),
        2
    );
}

#[test]
fn c4_disconnected_reward_takes_child_out_of_balance() {
    let reward = payment(&[OutPoint::null()], 100, own(), 0);
    let child = payment(&[OutPoint::new(reward.txid(), 0)], 90, own(), 0);
    let height = 4 + COINBASE_MATURITY as u8;
    let mut r = Run::new(wallet(), client(height));
    r.sync.backend.add(&reward, Some((4, hash(4))));
    r.sync
        .backend
        .add(&child, Some((height.into(), hash(height))));
    r.sync().unwrap();
    assert_eq!(r.live.balance().confirmed_sats, 90);
    let mut c = branch(height + 1);
    c.add(&reward, None);
    c.entries[0].category = TxCategory::Orphan;
    r.sync.backend = c;
    r.sync().unwrap();
    assert_eq!(r.live.txs()[&reward.txid()], StoredTx::conflicted(reward));
    assert!(r.live.transactions()[&child.txid()].conflicted);
    assert_eq!(r.live.balance(), Balance::default());
    roundtrip(&r.live);
}

#[test]
fn i8_full_history_recovers_an_evicted_disconnected_payment() {
    let tx = payment(&[prev(1)], 100, own(), DEFAULT_MAX_UNTRUSTED_BYTES);
    let mut r = Run::new(wallet(), client(OLD_TIP));
    r.sync.backend.add(&tx, Some((4, hash(4))));
    r.sync().unwrap();
    r.sync.backend = branch(7);
    assert_eq!(
        r.sync().unwrap().warnings,
        [SyncWarning::EvictedUntrusted { count: 1 }]
    );
    assert!(r.live.txs().is_empty());
    assert!(r.sync.session.raw_cache.is_empty());
    roundtrip(&r.live);
    r.sync.backend = branch(8);
    r.sync.backend.add(&tx, Some((8, hash(BRANCH + 8))));
    r.sync().unwrap();
    assert_eq!(
        r.live.txs()[&tx.txid()],
        StoredTx::core_confirmed(tx, 8, hash(BRANCH + 8))
    );
    assert_eq!(r.live.balance().confirmed_sats, 100);
    roundtrip(&r.live);
}
