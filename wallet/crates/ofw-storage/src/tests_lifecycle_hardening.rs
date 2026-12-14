//! Regression tests for staging lock order, fallback rollback, orphan sweep and safe erase.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::rc::Rc;

use ofw_keyslot::{ChangeCause, ChangeError, MissingFloor, SlotId};

use crate::keychain::{
    pwslot_account, KeychainBackend, KeychainDomain, MemoryKeychain, NoKeychain,
};
use crate::root::HardenedRoot;
use crate::tests_faulty_keychain::{on_nth, Fault, FaultyKeychain, Op};
use crate::tests_lifecycle::{pw, TestDir, T0};
use crate::unlock::{staging_account_for_dir, CreateAuth, Reauth};
use crate::wallet_create::create_wallet;
use crate::wallet_dir::{open_with_keychain, probe_wallet};
use crate::wallet_erase::erase_wallet;
use crate::{KeychainError, StorageError};

/// The floor reads of `Store::reauthenticate`, which must see the real floor.
const REAUTH_FLOOR_READS: usize = 1;

#[test]
fn create_wallet_checks_keychain_before_mkdir_and_locks_before_staging() {
    let dir = TestDir::new("stage-lock");
    let wdir = dir.wallet();
    let mut none = NoKeychain;
    assert_eq!(
        create_wallet(&wdir, CreateAuth::Keychain, &mut none, T0).unwrap_err(),
        StorageError::Keychain(KeychainError::Unavailable)
    );
    assert!(!wdir.exists());

    let locked = HardenedRoot::create_or_open(wdir.clone()).unwrap();
    let mut kc = MemoryKeychain::new();
    let staging = staging_account_for_dir(locked.path()).unwrap();
    kc.set(KeychainDomain::UnlockSecret, &staging, &[0x99u8; 32])
        .unwrap();
    let err = create_wallet(&wdir, CreateAuth::Keychain, &mut kc, T0).unwrap_err();
    assert_eq!(err, StorageError::InUse);
    assert_eq!(
        kc.get(KeychainDomain::UnlockSecret, &staging)
            .unwrap()
            .unwrap()
            .as_bytes(),
        &[0x99u8; 32]
    );
}

#[test]
fn fallback_create_mismatch_rolls_back_cleanly_and_retry_succeeds() {
    let dir = TestDir::new("fb-rollback");
    let (wdir, mut kc) = (dir.wallet(), MemoryKeychain::new());
    let bad = CreateAuth::KeychainWithPasswordFallback {
        typed: &pw("password-one-1"),
        retyped: &pw("password-two-2"),
    };
    let err = create_wallet(&wdir, bad, &mut kc, T0).unwrap_err();
    assert_eq!(
        err,
        StorageError::KeyslotChange(ChangeError::NotCommitted(ChangeCause::EnrollmentFailed))
    );
    assert!(!wdir.exists());
    assert!(kc
        .list_accounts(KeychainDomain::UnlockSecret)
        .unwrap()
        .is_empty());
    let floors = kc.list_accounts(KeychainDomain::VersionFloor).unwrap();
    assert_eq!(floors.len(), 1, "erase keeps the floor item");

    let pass = pw("matching-pass-1");
    let good = CreateAuth::KeychainWithPasswordFallback {
        typed: &pass,
        retyped: &pass,
    };
    let w = create_wallet(&wdir, good, &mut kc, T0).unwrap();
    assert_eq!(w.slot_ids().unwrap().len(), 2);
}

#[test]
fn stale_staging_is_cleaned_on_password_create_and_wrong_keychain_open() {
    let dir = TestDir::new("stale-stage");
    let (wdir, mut kc) = (dir.wallet(), MemoryKeychain::new());
    let staging = staging_account_for_dir(&wdir).unwrap();
    let dom = KeychainDomain::UnlockSecret;
    kc.set(dom, &staging, &[0x44u8; 32]).unwrap();
    let pass = pw("user-only-pass-1");
    let auth = CreateAuth::Password {
        typed: &pass,
        retyped: &pass,
    };
    let w = create_wallet(&wdir, auth, &mut kc, T0).unwrap();
    drop(w);
    assert!(kc.get(dom, &staging).unwrap().is_none());

    kc.set(dom, &staging, &[0x55u8; 32]).unwrap();
    assert_eq!(
        open_with_keychain(&wdir, &mut kc, MissingFloor::Refuse).unwrap_err(),
        StorageError::NoKeychainSlot
    );
    assert!(kc.get(dom, &staging).unwrap().is_none());
}

#[test]
fn a_failed_staging_cleanup_on_password_create_is_reported() {
    let dir = TestDir::new("stale-stage-fault");
    let (wdir, mut inner) = (dir.wallet(), MemoryKeychain::new());
    let staging = staging_account_for_dir(&wdir).unwrap();
    inner
        .set(KeychainDomain::UnlockSecret, &staging, &[0x44u8; 32])
        .unwrap();
    let staging_delete = |op, _, account: &str| op == Op::Delete && account.starts_with("staging.");
    let locked = || Fault::Fail(KeychainError::AuthFailed);
    let mut kc = FaultyKeychain::new(inner, on_nth(1, staging_delete, locked));
    let pass = pw("user-only-pass-2");
    let auth = CreateAuth::Password {
        typed: &pass,
        retyped: &pass,
    };

    let wallet = create_wallet(&wdir, auth, &mut kc, T0).expect("the password wallet");
    assert_eq!(
        wallet.keychain_cleanup_issue(),
        Some(KeychainError::AuthFailed)
    );
}

/// Lets reauthentication read the real floor, then reports a newer generation's floor.
fn floor_rises_after_reauth(
    reads: Rc<Cell<usize>>,
) -> impl FnMut(Op, KeychainDomain, &str) -> Fault + 'static {
    move |op, domain, _| {
        if op != Op::Get || domain != KeychainDomain::VersionFloor {
            return Fault::Pass;
        }
        reads.set(reads.get() + 1);
        match reads.get() {
            REAUTH_FLOOR_READS => Fault::Pass,
            _ => Fault::Value(99u64.to_le_bytes().to_vec()),
        }
    }
}

#[test]
fn failed_replace_never_sweeps_newer_generation_keychain_items() {
    let dir = TestDir::new("replace-fail");
    let (wdir, mut kc) = (dir.wallet(), MemoryKeychain::new());
    let mut w = create_wallet(&wdir, CreateAuth::Keychain, &mut kc, T0).unwrap();
    let (store_id, old_slot) = (w.store_id(), w.slot_ids().unwrap()[0]);
    let newer_acct = pwslot_account(store_id, SlotId::new([0xEE; 16]));
    kc.set(KeychainDomain::UnlockSecret, &newer_acct, &[0x77u8; 32])
        .unwrap();
    let floor_reads = Rc::new(Cell::new(0));
    let mut kc = FaultyKeychain::new(kc, floor_rises_after_reauth(Rc::clone(&floor_reads)));

    let next = pw("replacement-pass-1");
    let err = w
        .replace_password_slot(Reauth::Keychain, old_slot, &next, &next, &mut kc, T0 + 10)
        .unwrap_err();
    assert_eq!(err, StorageError::BelowFloor);
    assert!(
        floor_reads.get() > REAUTH_FLOOR_READS,
        "reauthentication passed"
    );
    assert!(w.is_locked());
    assert!(kc
        .inner
        .get(KeychainDomain::UnlockSecret, &newer_acct)
        .unwrap()
        .is_some());
}

#[test]
fn erase_wallet_refuses_non_wallet_and_corrupt_keyring_dirs() {
    let dir = TestDir::new("safe-erase");
    let plain = dir.0.join("docs");
    fs::create_dir(&plain).unwrap();
    fs::set_permissions(&plain, fs::Permissions::from_mode(0o700)).unwrap();
    let keep = plain.join("tax.pdf");
    fs::write(&keep, b"user-data").unwrap();
    let mut kc = MemoryKeychain::new();

    assert_eq!(erase_wallet(&plain, &mut kc), Err(StorageError::NotFound));
    assert_eq!(fs::read(&keep).unwrap(), b"user-data");
    assert_eq!(
        probe_wallet(&plain, &kc).unwrap(),
        crate::WalletProbe::Empty
    );

    let bad_kr = plain.join("keyring");
    fs::write(&bad_kr, b"not-a-valid-ofkr").unwrap();
    fs::set_permissions(&bad_kr, fs::Permissions::from_mode(0o600)).unwrap();
    assert!(matches!(
        erase_wallet(&plain, &mut kc),
        Err(StorageError::KeyslotStart(_))
    ));
    assert_eq!(fs::read(&keep).unwrap(), b"user-data");
}

#[test]
fn a_failed_staging_cleanup_on_keychain_create_is_reported() {
    let dir = TestDir::new("promote-stage-fault");
    let staging_delete = |op, _, account: &str| op == Op::Delete && account.starts_with("staging.");
    let locked = || Fault::Fail(KeychainError::AuthFailed);
    let inner = MemoryKeychain::new();
    let mut kc = FaultyKeychain::new(inner, on_nth(1, staging_delete, locked));
    let wallet = create_wallet(&dir.wallet(), CreateAuth::Keychain, &mut kc, T0).unwrap();
    assert_eq!(
        wallet.keychain_cleanup_issue(),
        Some(KeychainError::AuthFailed)
    );
}
