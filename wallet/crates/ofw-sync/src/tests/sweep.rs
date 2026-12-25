use super::{chain::with_headers, fault::sweep, fixtures::*, prepare::pruned};
use crate::{convert, CoreSync};
use bitcoin::OutPoint;
use ofw_wallet::{WalletState, WalletStore, DIFFICULTY_INTERVAL};

const MAX_RETRY_CALLS: usize = 32;

fn check_sweep(setup: impl Fn() -> Run) {
    let prior = setup();
    let mut clean = setup();
    clean.sync().unwrap();
    assert_ne!(prior.store.0, clean.store.0);
    let mut published = false;
    let mut saved = false;
    sweep(
        setup,
        |r| r.sync().map(|_| ()),
        |mut run, crash, label| {
            let live = crash && label == "state+cache.commit";
            let durable = live || crash && label == "store.save";
            published |= live;
            saved |= durable && !live;
            let expected = if live { &clean } else { &prior };
            roundtrip(&run.live);
            assert_eq!(run.live.to_snapshot_bytes(), expected.store.0);
            assert_eq!(run.sync.session.last_tip, expected.sync.session.last_tip);
            assert_eq!(run.sync.session.raw_cache, expected.sync.session.raw_cache);
            let bytes = run.store.load().unwrap().unwrap();
            let disk = if durable { &clean } else { &prior };
            assert_eq!(bytes, disk.store.0);
            retry(run, crash, bytes, &clean.store.0);
        },
    );
    assert!(published && saved);
}

fn retry(mut r: Run, crash: bool, bytes: Vec<u8>, after: &[u8]) {
    let restored = WalletState::from_snapshot_bytes(&bytes, NET).unwrap();
    roundtrip(&restored);
    if crash {
        r.live = restored;
        r.sync = CoreSync::new(r.sync.backend);
    }
    r.sync.backend.calls.clear();
    r.sync().unwrap();
    assert!(r.sync.backend.calls.len() <= MAX_RETRY_CALLS);
    assert_eq!(r.live.to_snapshot_bytes(), after);
    assert_eq!(r.store.0, after);
    assert_eq!(r.sync.session.last_tip, Some(r.live.tip()));
    roundtrip(&r.live);
}

fn initial() -> Run {
    let mut r = pruned();
    let script = r
        .live
        .derivation()
        .script_at(ofw_wallet::KeychainKind::External, 0)
        .unwrap();
    r.sync
        .backend
        .add(&payment(&[prev(1)], 100, script, 0), Some((6, hash(6))));
    r
}

#[test]
fn i5_sweep_pruned_top_up() {
    check_sweep(initial);
}

fn reorg() -> Run {
    let mut r = Run::new(wallet(), client(3));
    let a = received(1);
    let b = payment(&[OutPoint::new(a.txid(), 0)], 90, own(), 0);
    r.sync.backend.add(&a, Some((1, hash(1))));
    r.sync.backend.add(&b, None);
    r.sync().unwrap();
    assert_eq!(r.live.balance().spendable_sats, 0);
    // The longer branch replaces the tip above the last anchor and drops the spend.
    let mut c = client(4);
    c.hashes.insert(3, convert::rpc_hash(hash(30)));
    c.add(&a, Some((1, hash(1))));
    c.unspent(&a);
    r.sync.backend = c;
    r
}

#[test]
fn i5_sweep_reorg_above_retained_anchors() {
    check_sweep(reorg);
    let mut r = reorg();
    r.sync().unwrap();
    assert_eq!(r.live.balance().spendable_sats, 100);
}

#[test]
fn i4_i5_sweep_after_compaction() {
    let w = with_headers(2 * DIFFICULTY_INTERVAL);
    let cp = w.header_chain().checkpoint();
    assert_eq!(cp.height(), DIFFICULTY_INTERVAL);
    let setup = || {
        let mut c = super::mock::FaultCoreClient::new(w.tip().0, convert::rpc_hash(w.tip().1));
        c.hashes.insert(cp.height(), convert::rpc_hash(cp.hash()));
        Run::new(w.clone(), c)
    };
    check_sweep(setup);
    let mut r = setup();
    r.sync().unwrap();
    assert_eq!(r.live.header_chain().checkpoint(), cp);
    assert_eq!(r.live.header_chain().tip().0, cp.height());
    roundtrip(&r.live);
}

#[test]
fn i5_sweep_pending_rescan() {
    check_sweep(|| {
        let mut r = initial();
        r.sync
            .backend
            .imports
            .push_back(super::mock::Import::RescanFailed);
        assert!(matches!(r.sync(), Err(crate::SyncError::RescanPending(_))));
        r.sync.backend.info.prune_height = Some(6);
        r
    });
}
