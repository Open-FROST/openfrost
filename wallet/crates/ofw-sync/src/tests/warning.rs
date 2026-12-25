use super::{fixtures::*, prepare::pruned};
use crate::SyncError;
use ofw_wallet::{SyncWarning, WalletState, WalletStore, DEFAULT_MAX_UNTRUSTED_BYTES};

const CLAMPED: SyncWarning = SyncWarning::ClampedFromBirthday { birthday_height: 1 };

struct FailedSave;

impl WalletStore for FailedSave {
    type Error = ();

    fn load(&mut self) -> Result<Option<Vec<u8>>, ()> {
        Ok(None)
    }

    fn save(&mut self, _: &WalletState) -> Result<(), ()> {
        Err(())
    }
}

#[test]
fn c5_warns_once_for_a_clamped_rescan() {
    let mut r = pruned();
    assert_eq!(r.sync().unwrap().warnings, [CLAMPED]);
    assert_eq!(r.sync.session.pending_clamped_from, None);
    assert!(r.sync().unwrap().warnings.is_empty());
}

#[test]
fn c5_failed_save_keeps_warning_until_a_successful_retry() {
    let mut r = pruned();
    let before = r.store.0.clone();
    let result = r
        .sync
        .sync(&mut r.live, &mut FailedSave, &Default::default());
    assert!(matches!(result, Err(SyncError::SaveFailed)));
    r.unchanged(&before);
    assert_eq!(r.sync.session.pending_clamped_from, Some(1));
    assert_eq!(r.sync().unwrap().warnings, [CLAMPED]);
    assert_eq!(r.sync.session.pending_clamped_from, None);
    assert!(r.sync().unwrap().warnings.is_empty());
    assert_eq!(r.sync.backend.ranges.len(), 2);
    assert!(r.sync.backend.starts.is_empty());
}

#[test]
fn c5_prune_warning_keeps_the_eviction_count() {
    let mut c = client(9);
    c.info.pruned = true;
    c.info.prune_height = Some(5);
    let dust = payment(&[prev(1)], 1, own(), DEFAULT_MAX_UNTRUSTED_BYTES);
    c.add(&dust, None);
    let mut r = Run::new(wallet(), c);
    assert_eq!(
        r.sync().unwrap().warnings,
        [SyncWarning::EvictedUntrusted { count: 1 }, CLAMPED]
    );
}

fn recover_history(fail_save: bool, horizon: Option<u64>) {
    let mut r = pruned();
    if fail_save {
        let result = r
            .sync
            .sync(&mut r.live, &mut FailedSave, &Default::default());
        assert!(matches!(result, Err(SyncError::SaveFailed)));
    } else {
        assert_eq!(r.sync().unwrap().warnings, [CLAMPED]);
    }
    assert_eq!(r.live.balance().confirmed_sats, 0);
    let script = r
        .live
        .derivation()
        .script_at(ofw_wallet::KeychainKind::External, 0)
        .unwrap();
    let c = &mut r.sync.backend;
    c.info.pruned = horizon.is_some();
    c.info.prune_height = horizon;
    c.rescan_payment = Some((3, payment(&[prev(1)], 100, script, 0)));
    let warnings = r.sync().unwrap().warnings;
    assert_eq!(r.live.balance().confirmed_sats, 100);
    assert!(warnings.is_empty());
    assert_eq!(r.sync.session.pruned_horizon, None);
    assert!(r.sync().unwrap().warnings.is_empty());
    assert_eq!(r.sync.backend.starts, [1]);
    roundtrip(&r.live);
}

#[test]
fn c2_unpruning_restores_history_in_the_same_session() {
    recover_history(false, None);
}

#[test]
fn c2_lower_prune_height_restores_history_in_the_same_session() {
    recover_history(false, Some(1));
}

#[test]
fn c2_unpruning_after_failed_save_clears_pending_warning() {
    recover_history(true, None);
}

#[test]
fn c2_lower_prune_height_after_failed_save_clears_pending_warning() {
    recover_history(true, Some(1));
}

#[test]
fn c2_partial_recovery_still_warns_after_failed_save() {
    let mut r = pruned();
    let result = r
        .sync
        .sync(&mut r.live, &mut FailedSave, &Default::default());
    assert!(matches!(result, Err(SyncError::SaveFailed)));
    r.sync.backend.info.prune_height = Some(3);
    assert_eq!(r.sync().unwrap().warnings, [CLAMPED]);
    assert_eq!(r.sync.session.pruned_horizon, Some(3));
    r.sync.backend.info.prune_height = Some(4);
    assert!(r.sync().unwrap().warnings.is_empty());
    assert_eq!(r.sync.backend.starts, [3]);
}
