use super::fixtures::*;
use crate::{convert, scan::Round, Calls, CoreLimits, CoreSync, SyncError};
use bitcoin::Txid;
use ofw_core_rpc::RpcLimits;
use ofw_wallet::{StoredTx, VerifiedTx};

const REPLACEMENTS: u64 = 400;
const RECEIVED: u64 = 1_000;

/// One payment to the wallet, then its replacements. Only the last one is in the mempool.
fn versions(count: u64) -> Vec<VerifiedTx> {
    (0..=count)
        .map(|n| payment(&[prev(1)], RECEIVED + count - n, own(), 0))
        .collect()
}

fn replaced(all: &[VerifiedTx]) -> super::mock::FaultCoreClient {
    let mut c = client(6);
    let ids: Vec<_> = all.iter().map(|tx| c.add(tx, None)).collect();
    for (n, id) in ids.iter().enumerate() {
        let mut rivals = ids.clone();
        rivals.remove(n);
        let next = ids.get(n + 1).copied();
        c.entries[n].wallet_conflicts = rivals.clone();
        c.entries[n].replaced_by_txid = next;
        let raw = c.raw.get_mut(id).unwrap();
        raw.wallet_conflicts = rivals;
        raw.replaced_by_txid = next;
    }
    c.unspent(all.last().unwrap());
    c
}

fn check(r: &Run, all: &[VerifiedTx]) {
    let (last, old) = all.split_last().unwrap();
    assert_eq!(r.live.balance().untrusted_pending_sats, RECEIVED);
    assert!(!r.live.transactions()[&last.txid()].conflicted);
    for tx in old {
        assert_eq!(r.live.txs()[&tx.txid()], StoredTx::conflicted(tx.clone()));
    }
    roundtrip(&r.live);
}

#[test]
fn c4_syncs_hundreds_of_replacements_across_a_tip_change() {
    let all = versions(REPLACEMENTS);
    let mut c = replaced(&all);
    let mut next = c.info.clone();
    next.best_block_hash = convert::rpc_hash(hash(66));
    c.hashes.insert(6, next.best_block_hash);
    c.tips.extend([c.info.clone(), next]);
    let mut r = Run::new(wallet(), c);
    r.sync().unwrap();
    assert_eq!(r.live.tip(), (6, hash(66)));
    let calls = &r.sync.backend.calls;
    let reads = calls.iter().filter(|&&s| s == "rpc.listsinceblock").count();
    assert_eq!(reads, 2);
    check(&r, &all);
    r.sync().unwrap();
    check(&r, &all);
}

#[test]
fn c4_new_watch_wallet_drops_replaced_payments() {
    let all = versions(REPLACEMENTS);
    let mut r = Run::new(wallet(), replaced(&all));
    r.sync().unwrap();
    // A rescan of a blank wallet finds only blocks and the current mempool.
    let last = all.last().unwrap();
    let mut c = client(7);
    c.add(last, Some((7, hash(7))));
    c.unspent(last);
    r.sync = CoreSync::new(c);
    r.sync().unwrap();
    assert_eq!(r.sync.backend.ranges.len(), 1);
    assert_eq!(r.live.balance().confirmed_sats, RECEIVED);
    roundtrip(&r.live);
}

fn scan(r: &mut Run, max_conflict_ids_per_sync: usize) -> Result<Round, SyncError> {
    let limits = CoreLimits {
        max_conflict_ids_per_sync,
        ..Default::default()
    };
    r.sync.session.bind(&r.live);
    Calls::new(&mut r.sync.backend, &r.live, limits).scan(&mut r.sync.session, &r.live)
}

#[test]
fn c4_counts_a_conflict_once_per_transaction() {
    let all = versions(1);
    let mut c = replaced(&all);
    let copy = c.entries[0].clone();
    c.entries.push(copy);
    let mut r = Run::new(wallet(), c);
    assert!(matches!(scan(&mut r, 1), Err(SyncError::SyncIncomplete)));
    assert!(scan(&mut r, 2).is_ok());
}

#[test]
fn c4_conflict_budget_covers_a_full_history_reply_on_each_read() {
    const READS: usize = 4;
    let quoted_id = Txid::from_raw_hash(bitcoin::hashes::Hash::all_zeros())
        .to_string()
        .len()
        + 2;
    let ids = RpcLimits::HISTORY.http.max_body_bytes / quoted_id;
    assert!(CoreLimits::default().max_conflict_ids_per_sync >= READS * ids);
}
