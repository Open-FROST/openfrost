use super::fixtures::*;
use bitcoin::{OutPoint, ScriptBuf};
use ofw_wallet::{StoredTx, SyncUpdate, VerifiedTx, WalletState};

fn foreign() -> VerifiedTx {
    payment(&[prev(1)], 100, ScriptBuf::new(), 0)
}

fn spend(parent: &VerifiedTx, amount: u64, script: ScriptBuf) -> VerifiedTx {
    payment(&[OutPoint::new(parent.txid(), 0)], amount, script, 0)
}

fn history(mut records: Vec<StoredTx>, child: &VerifiedTx, confirmed: bool) -> Run {
    records.push(StoredTx::pending(child.clone(), true, false));
    let mut w = wallet();
    w.apply_sync_update(SyncUpdate::core((3, hash(3)), records))
        .unwrap();
    assert_eq!(w.transactions().len(), 1);
    assert!(w.txs().contains_key(&foreign().txid()));
    let mut c = client(6);
    c.add(child, confirmed.then(|| (4, hash(4))));
    c.unspent(child);
    Run::new(w, c)
}

fn check_twice(mut r: Run, expected: StoredTx, confirmed: bool) {
    let mut saved = None;
    for _ in 0..2 {
        r.sync().unwrap();
        assert_eq!(r.live.txs()[&foreign().txid()], expected);
        assert_eq!(
            r.live.balance().spendable_sats,
            if confirmed { 80 } else { 0 }
        );
        assert_eq!(
            r.live.balance().untrusted_pending_sats,
            if confirmed { 0 } else { 80 }
        );
        assert_eq!(r.live.to_snapshot_bytes(), r.store.0);
        roundtrip(&r.live);
        if let Some(previous) = saved {
            assert_eq!(r.store.0, previous);
        }
        saved = Some(r.store.0.clone());
        r.live = WalletState::from_snapshot_bytes(&r.store.0, NET).unwrap();
    }
}

fn anchored(confirmed: bool) {
    let anchor = StoredTx::core_confirmed(foreign(), 2, hash(2));
    let child = spend(&foreign(), 80, own());
    let r = history(vec![anchor.clone()], &child, confirmed);
    check_twice(r, anchor, confirmed);
}

#[test]
fn c4_omitted_foreign_anchor_with_confirmed_child() {
    anchored(true);
}

#[test]
fn c4_omitted_foreign_anchor_with_pending_child() {
    anchored(false);
}

#[test]
fn c4_omitted_foreign_parent_loses_stale_flags() {
    let old = StoredTx::pending(foreign(), true, true);
    let child = spend(&foreign(), 80, own());
    let r = history(vec![old], &child, false);
    check_twice(r, StoredTx::pending(foreign(), false, false), false);
}

#[test]
fn c4_listed_pending_descendant_supersedes_foreign_conflict() {
    let middle = spend(&foreign(), 90, ScriptBuf::new());
    let child = spend(&middle, 80, own());
    let records = vec![
        StoredTx::conflicted(foreign()),
        StoredTx::pending(middle, false, false),
    ];
    let r = history(records, &child, false);
    check_twice(r, StoredTx::pending(foreign(), false, false), false);
}

#[test]
fn c4_listed_pending_child_needs_disconnected_foreign_parent() {
    let old = StoredTx::core_confirmed(foreign(), 3, hash(3));
    let child = spend(&foreign(), 80, own());
    let mut r = history(vec![old], &child, false);
    r.sync
        .backend
        .hashes
        .insert(3, crate::convert::rpc_hash(hash(33)));
    check_twice(r, StoredTx::pending(foreign(), false, false), false);
}

#[test]
fn c4_stale_foreign_rival_cannot_outrank_listed_payment() {
    let rival = StoredTx::pending(foreign(), true, true);
    let listed = payment(&[prev(1)], 80, own(), 0);
    let r = history(vec![rival], &listed, false);
    assert!(r.live.transactions()[&listed.txid()].conflicted);
    check_twice(r, StoredTx::pending(foreign(), false, false), false);
}

#[test]
fn c4_confirmed_or_conflicted_child_does_not_clear_foreign_conflict() {
    for confirmed in [true, false] {
        let old = StoredTx::conflicted(foreign());
        let child = spend(&foreign(), 80, own());
        let mut r = history(vec![old.clone()], &child, confirmed);
        if !confirmed {
            r.sync.backend.entries[0].abandoned = Some(true);
            r.sync.backend.unspent.clear();
        }
        r.sync().unwrap();
        assert_eq!(r.live.txs()[&foreign().txid()], old);
        assert_eq!(
            r.live.balance().spendable_sats,
            if confirmed { 80 } else { 0 }
        );
        assert_eq!(r.live.balance().untrusted_pending_sats, 0);
        roundtrip(&r.live);
    }
}
