use super::fixtures::*;
use crate::{Calls, CoreLimits, SyncError};
use bitcoin::{OutPoint, ScriptBuf};
use ofw_core_rpc::TxCategory;
use ofw_wallet::{StoredTx, VerifiedTx, WalletError, MAX_MONEY};

fn first(tx: &VerifiedTx) -> OutPoint {
    OutPoint::new(tx.txid(), 0)
}

fn apply(r: &mut Run) -> Result<(), SyncError> {
    r.sync()?;
    assert_eq!(r.live.to_snapshot_bytes(), r.store.0);
    roundtrip(&r.live);
    Ok(())
}

fn spend() -> (Run, VerifiedTx, VerifiedTx) {
    let a = received(1);
    let b = payment(&[first(&a)], 90, own(), 0);
    let mut c = client(9);
    c.add(&a, Some((1, hash(1))));
    c.add(&b, None);
    (Run::new(wallet(), c), a, b)
}

#[test]
fn c4_change_only_consolidations_keep_exact_final_coin() {
    let w = super::prepare::ranged();
    let change = |n| {
        w.derivation()
            .script_at(ofw_wallet::KeychainKind::Internal, n)
            .unwrap()
    };
    let a = payment(&[prev(1)], 100, change(0), 0);
    let b = payment(&[first(&a)], 90, change(1), 0);
    let c = payment(&[first(&b)], 80, change(2), 0);
    let mut node = client(9);
    for (i, tx) in [(1, &a), (2, &b), (3, &c)] {
        node.add(tx, Some((i.into(), hash(i))));
        let mut send = node.entries.last().unwrap().clone();
        send.category = TxCategory::Send;
        node.entries.push(send);
    }
    node.unspent(&c);
    let mut r = Run::new(w, node);
    apply(&mut r).unwrap();
    assert_eq!(
        r.live.utxos().keys().copied().collect::<Vec<_>>(),
        [first(&c)]
    );
    assert_eq!(r.live.balance().spendable_sats, 80);
    assert_eq!(r.live.transactions().len(), 3);
}

#[test]
fn c4_abandoned_change_frees_inputs() {
    let (mut r, a, b) = spend();
    r.sync.backend.entries[1].abandoned = Some(true);
    apply(&mut r).unwrap();
    assert!(r.live.txs()[&b.txid()].server_conflicted());
    assert_eq!(r.live.utxos()[&first(&a)].value_sats, 100);
    assert_eq!(r.live.balance().spendable_sats, 100);
}

#[test]
fn c4_unspent_input_beats_evicted_spend() {
    let (mut r, a, b) = spend();
    r.sync.backend.unspent(&a);
    apply(&mut r).unwrap();
    assert!(r.live.txs()[&b.txid()].server_conflicted());
    assert_eq!(r.live.utxos()[&first(&a)].value_sats, 100);
    assert_eq!(r.live.balance().spendable_sats, 100);
}

#[test]
fn c4_conflict_metadata_releases_coins() {
    for mode in 0..5 {
        let (mut r, a, b) = spend();
        let c = &mut r.sync.backend;
        let rival = payment(&[first(&a)], 89, own(), 0);
        let id = c.add(&rival, Some((2, hash(2))));
        let raw = c.raw.get_mut(&crate::convert::rpc_id(b.txid())).unwrap();
        match mode {
            0 => raw.replaced_by_txid = Some(id),
            1 => raw.mempool_conflicts.push(id),
            2 => raw.wallet_conflicts.push(id),
            3 => raw.abandoned = Some(true),
            _ => {
                raw.confirmations = -1;
                c.entries[1].confirmations = -1;
            }
        }
        apply(&mut r).unwrap();
        assert!(r.live.txs()[&b.txid()].server_conflicted());
        assert_eq!(r.live.balance().spendable_sats, 89);
    }
}

#[test]
fn c4_orphan_coinbase_after_restore_is_history_only() {
    let coin = payment(&[OutPoint::null()], 100, own(), 0);
    let restored =
        ofw_wallet::WalletState::from_snapshot_bytes(&wallet().to_snapshot_bytes(), NET).unwrap();
    let mut r = Run::new(restored, client(12));
    r.sync.backend.add(&coin, None);
    r.sync.backend.entries[0].category = TxCategory::Orphan;
    apply(&mut r).unwrap();
    assert!(r.live.txs()[&coin.txid()].server_conflicted());
    assert!(r.live.utxos().is_empty());
}

fn rejected(txs: &[VerifiedTx]) {
    let mut r = Run::new(wallet(), client(5));
    for tx in txs {
        r.sync.backend.add(tx, None);
    }
    let before = r.store.0.clone();
    assert!(matches!(
        apply(&mut r),
        Err(SyncError::Wallet(WalletError::InvalidTransaction))
    ));
    r.unchanged(&before);
}

#[test]
fn c4_rejects_live_mempool_coinbase() {
    rejected(&[payment(&[OutPoint::null()], 100, own(), 0)]);
}

#[test]
fn c4_holds_back_a_fresh_immature_reward_spend() {
    let coin = payment(&[OutPoint::null()], 100, own(), 0);
    let b = payment(&[first(&coin)], 90, own(), 0);
    let mut r = Run::new(wallet(), client(5));
    r.sync.backend.add(&coin, Some((1, hash(1))));
    r.sync.backend.add(&b, None);
    apply(&mut r).unwrap();
    assert_eq!(r.live.txs()[&b.txid()], StoredTx::conflicted(b.clone()));
    assert_eq!(r.live.balance().spendable_sats, 0);
}

#[test]
fn c4_rejects_invalid_input_index() {
    let a = received(1);
    let b = payment(&[OutPoint::new(a.txid(), 1)], 90, own(), 0);
    rejected(&[a, b]);
}

#[test]
fn c4_rejects_input_sum_above_max_money() {
    let a = payment(&[prev(1)], MAX_MONEY, ScriptBuf::new(), 0);
    let b = payment(&[prev(2)], 1, ScriptBuf::new(), 0);
    let c = payment(&[first(&a), first(&b)], 1, own(), 0);
    rejected(&[a, b, c]);
}

#[test]
fn c4_checks_foreign_parent_before_filtering() {
    let a = payment(&[prev(1)], 1, ScriptBuf::new(), 0);
    let b = payment(&[first(&a)], 90, own(), 0);
    rejected(&[a, b]);
}
#[test]
fn c4_missing_pending_spend_frees_confirmed_input() {
    let (mut r, a, b) = spend();
    apply(&mut r).unwrap();
    r.sync.backend.entries.pop();
    r.sync.backend.unspent(&a);
    apply(&mut r).unwrap();
    assert!(r.live.txs()[&b.txid()].server_conflicted());
    assert_eq!(r.live.balance().spendable_sats, 100);
}

fn pruned_anchor() -> Run {
    let mut r = Run::new(wallet(), client(9));
    let tx = ofw_wallet::StoredTx::core_confirmed(received(1), 2, hash(2));
    r.live
        .apply_sync_update(ofw_wallet::SyncUpdate::core((3, hash(3)), vec![tx]))
        .unwrap();
    r.store.0 = r.live.to_snapshot_bytes();
    r.sync.backend.info.pruned = true;
    r.sync.backend.info.prune_height = Some(5);
    r.sync
        .backend
        .hashes
        .insert(2, crate::convert::rpc_hash(hash(2)));
    r
}

#[test]
fn c4_protects_active_anchor_below_scan_floor() {
    let mut r = pruned_anchor();
    apply(&mut r).unwrap();
    assert_eq!(r.live.balance().spendable_sats, 100);
}

#[test]
fn c4_disconnects_missing_pre_floor_anchor() {
    let mut r = pruned_anchor();
    r.sync
        .backend
        .hashes
        .insert(2, crate::convert::rpc_hash(hash(8)));
    r.sync
        .backend
        .hashes
        .insert(3, crate::convert::rpc_hash(hash(30)));
    apply(&mut r).unwrap();
    assert!(r.live.txs()[&received(1).txid()].server_conflicted());
    assert!(r.live.utxos().is_empty());
}

#[test]
fn c4_bounds_conflict_lists_across_replies() {
    let (mut r, _, b) = spend();
    let id = crate::convert::rpc_id(b.txid());
    r.sync
        .backend
        .raw
        .get_mut(&id)
        .unwrap()
        .wallet_conflicts
        .push(crate::convert::rpc_id(received(3).txid()));
    let limits = CoreLimits {
        max_conflict_ids_per_sync: 0,
        ..Default::default()
    };
    let mut calls = Calls::new(&mut r.sync.backend, &r.live, limits);
    assert!(matches!(
        calls.scan(&mut r.sync.session, &r.live),
        Err(SyncError::SyncIncomplete)
    ));
}

#[test]
fn c4_confirmed_rival_beats_pending_trust() {
    let (mut r, a, b) = spend();
    let rival = payment(&[first(&a)], 80, own(), 0);
    let winner = r.sync.backend.add(&rival, Some((3, hash(3))));
    let losing = crate::convert::rpc_id(b.txid());
    let raw = r.sync.backend.raw.get_mut(&losing).unwrap();
    raw.trusted = Some(true);
    raw.wallet_conflicts.push(winner);
    apply(&mut r).unwrap();
    assert!(r.live.txs()[&b.txid()].server_conflicted());
    assert_eq!(r.live.balance().spendable_sats, 80);
}

#[test]
fn c4_refuses_confirmed_spend_of_reported_unspent_output() {
    let (mut r, a, b) = spend();
    r.sync.backend.entries.pop();
    r.sync.backend.add(&b, Some((3, hash(3))));
    r.sync.backend.unspent(&a);
    let before = r.store.0.clone();
    assert!(matches!(r.sync(), Err(SyncError::BackendFailed(_))));
    r.unchanged(&before);
}
