//! Tests for a fallback create whose password step or last step fails. Create then rolls the
//! whole new wallet back under its erase record, whatever the failure.

#![forbid(unsafe_code)]

use ofw_keyslot::ChangeError;

use crate::fault::plan::{self, Call, Mode};
use crate::keychain::{KeychainBackend, KeychainDomain, MemoryKeychain};
use crate::tests_faulty_keychain::{on_nth, Fault, FaultyKeychain, Op};
use crate::tests_lifecycle::{pw, TestDir, T0};
use crate::unlock::{CreateAuth, WalletProbe};
use crate::wallet_create::create_wallet;
use crate::wallet_dir::probe_wallet;
use crate::{KeychainError, StorageError};

/// Runs a fallback create in `dir` whose two password entries match when `matching` holds.
fn fallback(
    dir: &TestDir,
    matching: bool,
    kc: &mut dyn KeychainBackend,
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

/// Runs a fallback create that fails once at the call `at`, and returns the result.
fn failed_once_at(
    dir: &TestDir,
    matching: bool,
    at: usize,
    kc: &mut MemoryKeychain,
) -> StorageError {
    plan::arm(Some((at, Mode::FailOnce)));
    let result = fallback(dir, matching, kc);
    plan::disarm();
    result.unwrap_err()
}

/// Checks that a failed create left no wallet: the made folder and every unlock item are gone.
fn assert_rolled_back(dir: &TestDir, kc: &MemoryKeychain) {
    assert!(!dir.wallet().exists());
    let items = kc.list_accounts(KeychainDomain::UnlockSecret).unwrap();
    assert!(items.is_empty(), "{items:?}");
}

#[test]
fn a_rollback_that_keeps_its_record_reports_an_unfinished_erase() {
    let calls = baseline("fallback-pending-base", false);
    // The memory keychain numbers no call, so the rollback's first numbered call is its first
    // wipe. Its last is the record's removal.
    let first_wipe = calls.iter().position(|c| c.op == "wipe").unwrap();
    let record_removal = calls.iter().rposition(|c| c.op == "unlink").unwrap();
    for at in [first_wipe, record_removal] {
        let dir = TestDir::new("fallback-pending");
        let mut kc = MemoryKeychain::new();
        let err = failed_once_at(&dir, false, at, &mut kc);
        assert_eq!(err, StorageError::ErasePending, "call {at}");
        let probed = probe_wallet(&dir.wallet(), &kc);
        assert_eq!(probed, Ok(WalletProbe::ErasePending), "call {at}");
    }
}

#[test]
fn a_fallback_whose_floor_raise_fails_rolls_back() {
    let dir = TestDir::new("fallback-cleanup");
    let floor_set = |op, domain, _: &str| op == Op::Set && domain == KeychainDomain::VersionFloor;
    let hook = on_nth(2, floor_set, || Fault::Fail(KeychainError::Unavailable));
    let mut kc = FaultyKeychain::new(MemoryKeychain::new(), hook);
    let err = fallback(&dir, true, &mut kc).unwrap_err();
    let cleanup = matches!(err, StorageError::KeyslotChange(ChangeError::Cleanup(_)));
    assert!(cleanup, "{err:?}");
    assert_rolled_back(&dir, &kc.inner);
}

#[test]
fn a_fallback_whose_commit_is_uncertain_rolls_back() {
    let calls = baseline("fallback-uncertain-base", true);
    let rename = calls.iter().rposition(|call| call.op == "rename").unwrap();
    let dir = TestDir::new("fallback-uncertain");
    let mut kc = MemoryKeychain::new();
    let err = failed_once_at(&dir, true, rename + 1, &mut kc);
    let uncertain = matches!(err, StorageError::KeyslotChange(ChangeError::Uncertain(_)));
    assert!(uncertain, "{err:?}");
    assert_rolled_back(&dir, &kc);
}

/// Create deletes its record last. A failed deletion rolls the whole wallet back.
#[test]
fn a_create_whose_record_stays_rolls_back() {
    let calls = baseline("fallback-record-base", true);
    let record_removal = calls.iter().rposition(|c| c.op == "unlink").unwrap();
    assert!(calls[record_removal].recorded && !calls[record_removal].temp);
    let dir = TestDir::new("fallback-record");
    let mut kc = MemoryKeychain::new();
    let err = failed_once_at(&dir, true, record_removal, &mut kc);
    assert!(
        matches!(err, StorageError::Io("erase_record", _)),
        "{err:?}"
    );
    assert_rolled_back(&dir, &kc);
}
