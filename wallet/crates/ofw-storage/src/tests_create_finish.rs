//! Tests for create's last step, the removal of its erase record. Create hands out a wallet only
//! once the removal is durable. Otherwise a power loss could bring the record back over a wallet
//! that holds the user's data.

#![forbid(unsafe_code)]

use ofw_keyslot::MissingFloor;

use crate::fault::plan::{self, Mode};
use crate::keychain::{KeychainBackend, KeychainDomain, MemoryKeychain};
use crate::tests_lifecycle::{TestDir, T0};
use crate::unlock::{CreateAuth, WalletProbe};
use crate::wallet_create::create_wallet;
use crate::wallet_dir::{open_with_keychain, probe_wallet};
use crate::StorageError;

type Failed = (TestDir, MemoryKeychain, StorageError, Vec<&'static str>);

/// Returns the position of create's last call, the sync after the record's unlink.
fn last_sync() -> usize {
    let dir = TestDir::new("finish-trace");
    plan::arm(None);
    let kc = &mut MemoryKeychain::new();
    let created = create_wallet(&dir.wallet(), CreateAuth::Keychain, kc, T0);
    let calls = plan::disarm();
    drop(created.unwrap());
    assert_eq!(calls[calls.len() - 2..], ["unlink", "sync"]);
    calls.len() - 1
}

/// Runs a keychain create whose call at `at` fails as `mode` says, and returns the create's folder,
/// keychain, error and numbered calls.
fn create_failing_at(label: &str, at: usize, mode: Mode) -> Failed {
    let (dir, mut kc) = (TestDir::new(label), MemoryKeychain::new());
    plan::arm(Some((at, mode)));
    let created = create_wallet(&dir.wallet(), CreateAuth::Keychain, &mut kc, T0);
    let calls = plan::disarm();
    let err = created.expect_err("create handed out the wallet");
    (dir, kc, err, calls)
}

/// A failed sync after the unlink changes nothing more, so the sync is create's last call. The
/// folder keeps the whole wallet, which the probe finds and the keychain item opens.
#[test]
fn a_failed_sync_after_the_records_removal_leaves_the_whole_wallet() {
    for mode in [Mode::FailOnce, Mode::Crash] {
        let at = last_sync();
        let (dir, mut kc, err, calls) = create_failing_at("finish-sync", at, mode);
        assert_eq!(err, StorageError::CreateNotDurable, "{mode:?}");
        let later = calls.get(at + 1..).unwrap_or_default();
        assert!(
            later.is_empty(),
            "{mode:?}: calls after the sync: {later:?}"
        );
        let probed = probe_wallet(&dir.wallet(), &kc);
        assert!(
            matches!(probed, Ok(WalletProbe::Locked { slot_count: 1, .. })),
            "{mode:?}: {probed:?}"
        );
        let opened = open_with_keychain(&dir.wallet(), &mut kc, MissingFloor::Refuse);
        assert!(opened.is_ok(), "{mode:?}: {:?}", opened.err());
    }
}

/// A failed unlink keeps the record, and the new wallet rolls back under the record.
#[test]
fn a_failed_unlink_of_the_record_rolls_the_create_back() {
    let (dir, kc, err, _) = create_failing_at("finish-unlink", last_sync() - 1, Mode::FailOnce);
    assert!(
        matches!(err, StorageError::Io("erase_record", _)),
        "{err:?}"
    );
    assert!(!dir.wallet().exists());
    let items = kc.list_accounts(KeychainDomain::UnlockSecret).unwrap();
    assert!(items.is_empty(), "{items:?}");
}

/// A crash at the unlink keeps the record, so create reports `ErasePending`.
#[test]
fn a_crash_at_the_unlink_of_the_record_keeps_the_record() {
    let (dir, kc, err, _) = create_failing_at("finish-crash", last_sync() - 1, Mode::Crash);
    assert_eq!(err, StorageError::ErasePending);
    assert_eq!(
        probe_wallet(&dir.wallet(), &kc),
        Ok(WalletProbe::ErasePending)
    );
}
