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
