//! Regression tests for keychain housekeeping reports and session metadata after a change.

#![forbid(unsafe_code)]

use ofw_keyslot::{ChangeError, MissingFloor};

use crate::keychain::{pwslot_account, KeychainBackend, KeychainDomain, MemoryKeychain};
use crate::tests_faulty_keychain::{on_nth, Fault, FaultyKeychain, Op};
use crate::tests_lifecycle::{pw, TestDir, T0};
use crate::unlock::{CreateAuth, Reauth};
use crate::wallet_create::create_wallet;
use crate::wallet_dir::open_with_keychain;
use crate::{KeychainError, StorageError};

fn unlock_list(op: Op, domain: KeychainDomain, _: &str) -> bool {
    op == Op::List && domain == KeychainDomain::UnlockSecret
}

#[test]
fn open_reports_a_failed_keychain_sweep_and_the_next_open_clears_it() {
    let dir = TestDir::new("hk-open");
    let (wdir, mut kc) = (dir.wallet(), MemoryKeychain::new());
    drop(create_wallet(&wdir, CreateAuth::Keychain, &mut kc, T0).unwrap());
    let hook = on_nth(1, unlock_list, || Fault::Fail(KeychainError::AuthFailed));
    let mut faulty = FaultyKeychain::new(kc, hook);

    let w = open_with_keychain(&wdir, &mut faulty, MissingFloor::Refuse).expect("open works");
    assert_eq!(w.keychain_cleanup_issue(), Some(KeychainError::AuthFailed));
    drop(w);
    let w = open_with_keychain(&wdir, &mut faulty, MissingFloor::Refuse).unwrap();
    assert_eq!(w.keychain_cleanup_issue(), None);
}

#[test]
fn replace_reports_an_old_keychain_item_that_it_could_not_delete() {
    let dir = TestDir::new("hk-replace");
    let (wdir, mut kc) = (dir.wallet(), MemoryKeychain::new());
    let mut w = create_wallet(&wdir, CreateAuth::Keychain, &mut kc, T0).unwrap();
    let old_acct = pwslot_account(w.store_id(), w.slot_ids().unwrap()[0]);
    let target = old_acct.clone();
    let old_delete = move |op, _, account: &str| op == Op::Delete && account == target;
    let hook = on_nth(1, old_delete, || Fault::Fail(KeychainError::AuthFailed));
    let mut faulty = FaultyKeychain::new(kc, hook);
    let pass = pw("correct-horse-replace-1");

    let old_slot = w.slot_ids().unwrap()[0];
    w.replace_password_slot(
        Reauth::Keychain,
        old_slot,
        &pass,
        &pass,
        &mut faulty,
        T0 + 1,
    )
    .expect("replace commits");
    assert_eq!(w.keychain_cleanup_issue(), Some(KeychainError::AuthFailed));
    assert!(faulty
        .inner
        .get(KeychainDomain::UnlockSecret, &old_acct)
        .unwrap()
        .is_some());
}

#[test]
fn a_change_that_commits_and_then_locks_keeps_its_new_metadata() {
    let dir = TestDir::new("hk-meta");
    let (wdir, mut kc) = (dir.wallet(), MemoryKeychain::new());
    let mut w = create_wallet(&wdir, CreateAuth::Keychain, &mut kc, T0).unwrap();
    let floor_set = |op, domain, _: &str| op == Op::Set && domain == KeychainDomain::VersionFloor;
    let hook = on_nth(1, floor_set, || Fault::Fail(KeychainError::AuthFailed));
    let mut faulty = FaultyKeychain::new(kc, hook);
    let pass = pw("correct-horse-meta-1");

    let err = w.add_password_slot(Reauth::Keychain, &pass, &pass, &mut faulty);
    assert!(matches!(
        err,
        Err(StorageError::KeyslotChange(ChangeError::Cleanup(_)))
    ));
    assert!(w.is_locked());
    assert_eq!(w.generation(), Some(2));
    assert_eq!(w.slot_ids().unwrap().len(), 2);
}
