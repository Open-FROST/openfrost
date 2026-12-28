//! Regression tests for keychain readback, promotion and the rollback that erase can finish.

#![forbid(unsafe_code)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use ofw_keyslot::{ChangeCause, ChangeError};

use crate::fault::plan::{self, Mode};

use crate::keychain::{KeychainBackend, KeychainDomain, MemoryKeychain};
use crate::tests_create::private_file;
use crate::tests_erase_recovery::assert_erased;
use crate::tests_faulty_keychain::{on_nth, Fault, FaultyKeychain, Op};
use crate::tests_lifecycle::{pw, TestDir, T0};
use crate::unlock::{CreateAuth, WalletProbe};
use crate::wallet_create::create_wallet;
use crate::wallet_dir::probe_wallet;
use crate::wallet_erase::erase_wallet;
use crate::{KeychainError, StorageError};

fn accounts(kc: &MemoryKeychain, domain: KeychainDomain) -> Vec<String> {
    kc.list_accounts(domain).unwrap()
}

#[test]
fn enrollment_uses_the_secret_that_the_keychain_reads_back() {
    let dir = TestDir::new("create-readback");
    let wdir = dir.wallet();
    let staging_get = |op, _, account: &str| op == Op::Get && account.starts_with("staging.");
    let hook = on_nth(1, staging_get, || Fault::Value(vec![0x5A; 32]));
    let mut kc = FaultyKeychain::new(MemoryKeychain::new(), hook);

    let err = create_wallet(&wdir, CreateAuth::Keychain, &mut kc, T0).unwrap_err();
    let mismatch = ChangeError::NotCommitted(ChangeCause::EnrollmentFailed);
    assert_eq!(err, StorageError::KeyslotChange(mismatch));
    assert!(!wdir.exists());
    assert!(accounts(&kc.inner, KeychainDomain::UnlockSecret).is_empty());
}

#[test]
fn a_failed_promotion_rolls_the_create_back() {
    let dir = TestDir::new("create-promote");
    let wdir = dir.wallet();
    let pwslot_set = |op, _, account: &str| op == Op::Set && account.starts_with("pwslot.");
    let mut kc = FaultyKeychain::new(MemoryKeychain::new(), on_nth(1, pwslot_set, || Fault::Skip));

    let err = create_wallet(&wdir, CreateAuth::Keychain, &mut kc, T0).unwrap_err();
    assert_eq!(err, StorageError::Keychain(KeychainError::NotFound));
    assert!(!wdir.exists());
    assert!(accounts(&kc.inner, KeychainDomain::UnlockSecret).is_empty());
}

/// Interrupts a fallback rollback with a stray file and lets erase finish the rollback.
fn interrupt_and_resume_a_fallback_rollback(wdir: &Path) {
    let stray = wdir.join("state-0000000000000001/.DS_Store");
    let plant = stray.clone();
    let pwslot_delete = |op, _, account: &str| op == Op::Delete && account.starts_with("pwslot.");
    let hook = on_nth(1, pwslot_delete, move || {
        private_file(&plant, b"finder");
        Fault::Pass
    });
    let mut kc = FaultyKeychain::new(MemoryKeychain::new(), hook);
    let (one, two) = (pw("correct-horse-first-4"), pw("correct-horse-second-4"));
    let auth = CreateAuth::KeychainWithPasswordFallback {
        typed: &one,
        retyped: &two,
    };

    assert!(create_wallet(wdir, auth, &mut kc, T0).is_err());
    let mut kc = kc.inner;
    assert_eq!(probe_wallet(wdir, &kc), Ok(WalletProbe::ErasePending));
    fs::remove_file(&stray).unwrap();
    erase_wallet(wdir, &mut kc).expect("erase finishes the rollback");
    assert!(accounts(&kc, KeychainDomain::UnlockSecret).is_empty());
}

#[test]
fn an_interrupted_fallback_rollback_leaves_an_erase_that_finishes() {
    let dir = TestDir::new("create-rollback");
    interrupt_and_resume_a_fallback_rollback(&dir.wallet());
    assert_erased(&dir.wallet());
}

#[test]
fn a_resumed_rollback_keeps_a_directory_that_create_found() {
    let dir = TestDir::new("create-rollback-found");
    fs::create_dir(dir.wallet()).unwrap();
    fs::set_permissions(dir.wallet(), fs::Permissions::from_mode(0o755)).unwrap();
    interrupt_and_resume_a_fallback_rollback(&dir.wallet());
    assert_erased(&dir.wallet());
}

/// The live item stays, and proves ownership to the erase that finishes the rollback.
#[test]
fn a_failed_item_deletion_keeps_the_rollback_record() {
    let dir = TestDir::new("create-rollback-item");
    let wdir = dir.wallet();
    let pwslot_delete = |op, _, account: &str| op == Op::Delete && account.starts_with("pwslot.");
    let locked = || Fault::Fail(KeychainError::AuthFailed);
    let mut kc = FaultyKeychain::new(MemoryKeychain::new(), on_nth(1, pwslot_delete, locked));
    let (one, two) = (pw("correct-horse-first-5"), pw("correct-horse-second-5"));
    let auth = CreateAuth::KeychainWithPasswordFallback {
        typed: &one,
        retyped: &two,
    };

    let err = create_wallet(&wdir, auth, &mut kc, T0).unwrap_err();
    assert_eq!(err, StorageError::ErasePending);
    let mut kc = kc.inner;
    assert_eq!(probe_wallet(&wdir, &kc), Ok(WalletProbe::ErasePending));
    erase_wallet(&wdir, &mut kc).expect("erase finishes the rollback");
    assert!(accounts(&kc, KeychainDomain::UnlockSecret).is_empty());
}

/// Returns the numbered call of a keychain create that reads the first state for adoption. That
/// read follows the keyring's rename.
fn create_adoption_read() -> usize {
    let dir = TestDir::new("create-adopt-trace");
    plan::arm(None);
    let created = create_wallet(
        &dir.wallet(),
        CreateAuth::Keychain,
        &mut MemoryKeychain::new(),
        T0,
    );
    let calls = plan::disarm();
    drop(created.unwrap());
    let renamed = calls.iter().rposition(|op| *op == "rename").unwrap();
    renamed
        + calls[renamed..]
            .iter()
            .position(|op| *op == "read")
            .unwrap()
}

#[test]
fn a_create_whose_first_adoption_fails_rolls_back() {
    let at = create_adoption_read();
    let dir = TestDir::new("create-adopt-fails");
    let (wdir, mut kc) = (dir.wallet(), MemoryKeychain::new());
    plan::arm(Some((at, Mode::FailOnce)));
    let err = create_wallet(&wdir, CreateAuth::Keychain, &mut kc, T0).unwrap_err();
    plan::disarm();
    let damaged = matches!(err, StorageError::KeyslotChange(ChangeError::Damaged(_)));
    assert!(damaged, "{err:?}");
    assert!(!wdir.exists());
    assert!(accounts(&kc, KeychainDomain::UnlockSecret).is_empty());
}

/// The first read succeeds but the item changes before the record can go.
#[test]
fn enrollment_rechecks_the_live_secret_at_the_commit_boundary() {
    let pass = pw("readback-after-fallback");
    let fallback = CreateAuth::KeychainWithPasswordFallback {
        typed: &pass,
        retyped: &pass,
    };
    for (auth, reads) in [(CreateAuth::Keychain, 2), (fallback, 3)] {
        let dir = TestDir::new("final-read");
        let live = |op, _, account: &str| op == Op::Get && account.starts_with("pwslot.");
        let hook = on_nth(reads, live, || Fault::Value(Vec::new()));
        let mut kc = FaultyKeychain::new(MemoryKeychain::new(), hook);
        let result = create_wallet(&dir.wallet(), auth, &mut kc, T0).map(drop);
        assert_eq!(
            result,
            Err(StorageError::Keychain(KeychainError::InvalidData))
        );
        assert!(!dir.wallet().exists());
        assert!(accounts(&kc.inner, KeychainDomain::UnlockSecret).is_empty());
    }
}
