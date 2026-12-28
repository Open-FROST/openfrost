use super::{
    fixtures::*,
    prepare::{pruned, ranged},
};
use crate::{CoreLimits, SyncError};
use ofw_wallet::{Checkpoint, KeychainKind, WalletState};

fn committed() -> Run {
    let mut r = pruned();
    let own = r
        .live
        .derivation()
        .script_at(KeychainKind::External, 0)
        .unwrap();
    let tx = payment(&[prev(1)], 100, own, 0);
    r.sync.backend.add(&tx, Some((7, hash(7))));
    r.sync().unwrap();
    assert_eq!(r.sync.session.last_tip, Some(r.live.tip()));
    assert_eq!(r.sync.session.pruned_horizon, Some(5));
    assert_eq!(r.sync.session.raw_cache.len(), 1);
    r
}

#[test]
fn i6_switch_resets_before_first_call_even_on_error() {
    for next in [
        wallet(),
        WalletState::new(ranged().derivation().clone(), 2, Checkpoint::genesis(NET)).unwrap(),
    ] {
        let mut r = committed();
        r.live = next;
        r.store.0 = r.live.to_snapshot_bytes();
        let limits = CoreLimits {
            max_rpc_calls_per_sync: 0,
            ..Default::default()
        };
        assert!(matches!(
            r.sync.sync(&mut r.live, &mut r.store, &limits),
            Err(SyncError::SyncIncomplete)
        ));
        let s = r.sync.session();
        assert!(s.raw_cache.is_empty() && !s.wallet_ready);
        assert_eq!(s.imported_range_end, None);
        assert_eq!(s.pending_rescan_from, None);
        assert_eq!(s.pending_clamped_from, None);
        assert_eq!(s.pruned_horizon, None);
        assert_eq!(s.last_tip(), None);
        r.sync.backend = client(3);
        r.sync().unwrap();
        assert!(r.live.txs().is_empty());
        assert_eq!(r.sync.backend.ranges.len(), 1);
    }
}

#[test]
fn i6_rechecks_watch_wallet_after_restart() {
    let mut r = committed();
    let c = &mut r.sync.backend;
    c.descriptors.clear();
    c.calls.clear();
    c.ranges.clear();
    r.sync().unwrap();
    assert!(r.sync.backend.calls.contains(&"rpc.ensure_watch_wallet"));
    assert_eq!(r.sync.backend.ranges, [Some((0, 1001))]);
}

#[test]
fn i9_pending_import_is_reconciled_before_retry() {
    let mut r = pruned();
    r.sync.backend.imports.clear();
    r.sync
        .backend
        .imports
        .push_back(super::mock::Import::Uncertain);
    assert!(matches!(r.sync(), Err(SyncError::RescanPending(_))));
    r.sync().unwrap();
    assert_eq!(r.sync.backend.ranges.len(), 1);
    assert_eq!(r.sync.backend.starts, [5]);
}

#[test]
fn i9_same_session_skips_repeated_rescan() {
    let mut r = committed();
    r.sync.backend.ranges.clear();
    r.sync().unwrap();
    assert!(r.sync.backend.ranges.is_empty());
    assert!(r.sync.backend.starts.is_empty());
}
