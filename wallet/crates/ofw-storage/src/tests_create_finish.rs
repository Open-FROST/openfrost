//! Tests for create's last step, the removal of its erase record. Create hands out a wallet only
//! once the removal is durable. Otherwise a power loss could bring the record back over a wallet
//! that holds the user's data.

#![forbid(unsafe_code)]

use crate::fault::plan::{self, Mode};
use crate::keychain::{KeychainBackend, KeychainDomain, MemoryKeychain};
use crate::tests_lifecycle::{TestDir, T0};
use crate::unlock::{CreateAuth, WalletProbe};
use crate::wallet_create::create_wallet;
use crate::wallet_dir::probe_wallet;
use crate::StorageError;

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

/// Runs a keychain create whose last sync fails as `mode` says.
fn create_with_failed_last_sync(label: &str, mode: Mode) -> (TestDir, MemoryKeychain, bool) {
    let at = last_sync();
    let (dir, mut kc) = (TestDir::new(label), MemoryKeychain::new());
    plan::arm(Some((at, mode)));
    let created = create_wallet(&dir.wallet(), CreateAuth::Keychain, &mut kc, T0);
    plan::disarm();
    let failed = matches!(created, Err(StorageError::Io("erase_record", _)));
    (dir, kc, failed)
}

/// Create writes the record again and rolls the new wallet back under the record.
#[test]
fn a_failed_sync_after_the_records_removal_rolls_the_create_back() {
    let (dir, kc, failed) = create_with_failed_last_sync("finish-sync", Mode::FailOnce);
    assert!(failed, "create handed out the wallet");
    assert!(!dir.wallet().exists());
    let items = kc.list_accounts(KeychainDomain::UnlockSecret).unwrap();
    assert!(items.is_empty(), "{items:?}");
}

/// A record that can't go back leaves the folder to the probe, and create still fails.
#[test]
fn a_create_that_cannot_put_its_record_back_fails_and_leaves_the_folder() {
    let (dir, kc, failed) = create_with_failed_last_sync("finish-crash", Mode::Crash);
    assert!(failed, "create handed out the wallet");
    let probed = probe_wallet(&dir.wallet(), &kc);
    assert!(
        matches!(probed, Ok(WalletProbe::Locked { .. })),
        "{probed:?}"
    );
}
