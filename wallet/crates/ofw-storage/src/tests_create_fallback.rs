//! Tests for the outcome that a fallback create reports when the password step fails. Create
//! names a missing password, an added password whose commit didn't finish, an unconfirmed
//! password and an unfinished rollback apart.

#![forbid(unsafe_code)]

use ofw_keyslot::ChangeError;

use crate::fault::plan::{self, Call, Mode};
use crate::keychain::{KeychainDomain, MemoryKeychain};
use crate::layout::{ERASE_FILE, KEYRING_FILE};
use crate::tests_crash_support::record_write;
use crate::tests_faulty_keychain::{on_nth, Fault, FaultyKeychain, Op};
use crate::tests_lifecycle::{pw, TestDir, T0};
use crate::unlock::{CreateAuth, WalletProbe};
use crate::wallet_create::create_wallet;
use crate::wallet_dir::probe_wallet;
use crate::{Incomplete, KeychainError, StorageError};

/// Runs a fallback create in `dir` whose two password entries match when `matching` holds.
fn fallback(
    dir: &TestDir,
    matching: bool,
    kc: &mut dyn crate::KeychainBackend,
) -> Result<(), StorageError> {
    let (one, two) = (pw("fallback-password-1"), pw("fallback-password-2"));
    let retyped = if matching { &one } else { &two };
    let auth = CreateAuth::KeychainWithPasswordFallback {
        typed: &one,
        retyped,
    };
    create_wallet(&dir.wallet(), auth, kc, T0).map(drop)
}

/// Numbers the calls of a fallback create without faults, watching the wallet's erase record.
fn baseline(label: &str, matching: bool) -> Vec<Call> {
    let dir = TestDir::new(label);
    plan::arm_watching(None, Some(dir.wallet()));
    let _ = fallback(&dir, matching, &mut MemoryKeychain::new());
    plan::disarm_calls()
}

/// Runs a fallback create that fails as `target` says, and returns the result.
fn faulted(dir: &TestDir, matching: bool, target: (usize, Mode)) -> Result<(), StorageError> {
    plan::arm(Some(target));
    let result = fallback(dir, matching, &mut MemoryKeychain::new());
    plan::disarm();
    result
}

#[test]
fn a_rollback_whose_record_never_appears_keeps_the_whole_wallet() {
    let calls = baseline("fallback-unpublished-base", false);
    let create = record_write(&calls) + 1;
    assert_eq!(calls[create].op, "create");
    let dir = TestDir::new("fallback-unpublished");
    // The crash also fails every later call, the record's read included.
    let result = faulted(&dir, false, (create, Mode::Crash));
    let unadded = Incomplete::FallbackPassword;
    assert_eq!(result, Err(StorageError::CreatedIncomplete(unadded)));
    assert!(dir.wallet().join(KEYRING_FILE).exists());
    assert!(!dir.wallet().join(ERASE_FILE).exists());
}

#[test]
fn a_rollback_that_keeps_its_record_reports_an_unfinished_erase() {
    let calls = baseline("fallback-pending-base", false);
    // The first call with the record is the sync after the record's rename. The memory keychain
    // numbers no call, so the erase's first numbered deletion is its first wipe.
    let published = calls.iter().position(|call| call.recorded).unwrap();
    let first_wipe = published
        + calls[published..]
            .iter()
            .position(|c| c.op == "wipe")
            .unwrap();
    for at in [published, first_wipe] {
        let dir = TestDir::new("fallback-pending");
        let result = faulted(&dir, false, (at, Mode::FailOnce));
        assert_eq!(result, Err(StorageError::ErasePending), "call {at}");
        let kc = MemoryKeychain::new();
        assert_eq!(
            probe_wallet(&dir.wallet(), &kc),
            Ok(WalletProbe::ErasePending)
        );
    }
}

#[test]
fn an_added_password_whose_floor_raise_fails_reports_the_password_added() {
    let dir = TestDir::new("fallback-cleanup");
    let floor_set = |op, domain, _: &str| op == Op::Set && domain == KeychainDomain::VersionFloor;
    let hook = on_nth(2, floor_set, || Fault::Fail(KeychainError::Unavailable));
    let mut kc = FaultyKeychain::new(MemoryKeychain::new(), hook);
    let err = fallback(&dir, true, &mut kc).unwrap_err();
    let StorageError::CreatedIncomplete(Incomplete::FallbackCommitted(change)) = err else {
        panic!("reported {err:?}");
    };
    assert!(matches!(change, ChangeError::Cleanup(_)), "{change:?}");
    let probed = probe_wallet(&dir.wallet(), &kc.inner);
    assert!(matches!(
        probed,
        Ok(WalletProbe::Locked { slot_count: 2, .. })
    ));
}

#[test]
fn a_password_whose_commit_is_uncertain_reports_the_password_unconfirmed() {
    let calls = baseline("fallback-uncertain-base", true);
    let rename = calls.iter().rposition(|call| call.op == "rename").unwrap();
    let dir = TestDir::new("fallback-uncertain");
    let err = faulted(&dir, true, (rename + 1, Mode::FailOnce)).unwrap_err();
    let StorageError::CreatedIncomplete(Incomplete::FallbackUnconfirmed(change)) = err else {
        panic!("reported {err:?}");
    };
    assert!(matches!(change, ChangeError::Uncertain(_)), "{change:?}");
}
