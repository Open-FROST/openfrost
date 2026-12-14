//! Regression tests for erase's proof of ownership, its record and the directory it leaves.

#![forbid(unsafe_code)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use crate::fault::plan::{self, Mode};
use crate::keychain::{floor_account, KeychainBackend, KeychainDomain, MemoryKeychain};
use crate::tests_faulty_keychain::{on_nth, Fault, FaultyKeychain, Op};
use crate::tests_lifecycle::{TestDir, T0};
use crate::unlock::{CreateAuth, WalletProbe};
use crate::wallet_create::create_wallet;
use crate::wallet_dir::probe_wallet;
use crate::wallet_erase::erase_wallet;
use crate::KeychainError;

fn keychain_wallet(wdir: &Path, kc: &mut MemoryKeychain) -> String {
    let wallet = create_wallet(wdir, CreateAuth::Keychain, kc, T0).unwrap();
    floor_account(wallet.store_id())
}

/// Checks that an erase left its directory, and nothing in the directory.
pub(crate) fn assert_erased(wdir: &Path) {
    let left: Vec<_> = fs::read_dir(wdir)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert!(left.is_empty(), "erase left {left:?}");
}

fn unlock_items(kc: &MemoryKeychain) -> Vec<String> {
    kc.list_accounts(KeychainDomain::UnlockSecret).unwrap()
}

#[test]
fn erase_deletes_the_store_items_when_the_floor_item_is_missing() {
    let dir = TestDir::new("erase-no-floor");
    let (wdir, mut kc) = (dir.wallet(), MemoryKeychain::new());
    let floor = keychain_wallet(&wdir, &mut kc);
    kc.delete(KeychainDomain::VersionFloor, &floor).unwrap();

    erase_wallet(&wdir, &mut kc).expect("erase");
    assert!(unlock_items(&kc).is_empty());
}

#[test]
fn a_failed_floor_check_stops_erase_with_its_record_kept() {
    let dir = TestDir::new("erase-floor-fault");
    let (wdir, mut inner) = (dir.wallet(), MemoryKeychain::new());
    keychain_wallet(&wdir, &mut inner);
    let floor_get = |op, domain, _: &str| op == Op::Get && domain == KeychainDomain::VersionFloor;
    let locked = || Fault::Fail(KeychainError::AuthFailed);
    let mut kc = FaultyKeychain::new(inner, on_nth(2, floor_get, locked));

    assert!(erase_wallet(&wdir, &mut kc).is_err());
    let mut kc = kc.inner;
    assert_eq!(unlock_items(&kc).len(), 1);
    assert_eq!(probe_wallet(&wdir, &kc), Ok(WalletProbe::ErasePending));
    erase_wallet(&wdir, &mut kc).expect("the retry finishes");
    assert!(unlock_items(&kc).is_empty());
}

#[test]
fn erase_finishes_and_keeps_a_file_that_the_user_left_in_the_directory() {
    let dir = TestDir::new("erase-stray");
    let (wdir, mut kc) = (dir.wallet(), MemoryKeychain::new());
    keychain_wallet(&wdir, &mut kc);
    let stray = wdir.join(".DS_Store");
    fs::write(&stray, b"finder").unwrap();

    erase_wallet(&wdir, &mut kc).expect("erase");
    assert!(unlock_items(&kc).is_empty());
    fs::remove_file(&stray).unwrap();
    assert_erased(&wdir);
}

#[test]
fn erase_is_done_once_its_record_is_unlinked() {
    let dir = TestDir::new("erase-last-sync");
    let (first, second, mut kc) = (dir.0.join("one"), dir.0.join("two"), MemoryKeychain::new());
    keychain_wallet(&first, &mut kc);
    keychain_wallet(&second, &mut kc);
    plan::arm(None);
    erase_wallet(&first, &mut kc).unwrap();
    let calls = plan::disarm();
    assert_eq!(calls[calls.len() - 2..], ["unlink", "sync"]);

    plan::arm(Some((calls.len() - 1, Mode::FailOnce)));
    let erased = erase_wallet(&second, &mut kc);
    plan::disarm();
    assert_eq!(erased, Ok(()));
    assert_erased(&second);
}

#[test]
fn a_resumed_erase_stops_on_a_keyring_that_it_cannot_read() {
    let dir = TestDir::new("erase-resume-unreadable");
    let (wdir, mut kc) = (dir.wallet(), MemoryKeychain::new());
    keychain_wallet(&wdir, &mut kc);
    let (keyring, record) = (wdir.join("keyring"), wdir.join("erase"));
    fs::write(&record, b"OFERASE1").unwrap();
    fs::set_permissions(&record, fs::Permissions::from_mode(0o600)).unwrap();
    fs::set_permissions(&keyring, fs::Permissions::from_mode(0o644)).unwrap();

    assert!(erase_wallet(&wdir, &mut kc).is_err());
    assert_eq!(unlock_items(&kc).len(), 1);
    assert!(keyring.exists() && record.exists());
    fs::set_permissions(&keyring, fs::Permissions::from_mode(0o600)).unwrap();
    erase_wallet(&wdir, &mut kc).expect("the retry finishes");
    assert!(unlock_items(&kc).is_empty());
}

#[test]
fn a_resumed_erase_skips_the_proof_only_for_a_keyring_that_its_wipe_reached() {
    let dir = TestDir::new("erase-resume-unparseable");
    let (wdir, mut kc) = (dir.wallet(), MemoryKeychain::new());
    keychain_wallet(&wdir, &mut kc);
    let (keyring, record) = (wdir.join("keyring"), wdir.join("erase"));
    fs::write(&record, b"OFERASE1").unwrap();
    fs::set_permissions(&record, fs::Permissions::from_mode(0o600)).unwrap();
    let mut bytes = fs::read(&keyring).unwrap();
    bytes.push(0);
    fs::write(&keyring, &bytes).unwrap();

    assert!(erase_wallet(&wdir, &mut kc).is_err());
    assert_eq!(unlock_items(&kc).len(), 1);
    assert!(keyring.exists() && record.exists());
    bytes[..4].fill(0);
    fs::write(&keyring, &bytes).unwrap();
    erase_wallet(&wdir, &mut kc).expect("the wipe had begun");
    assert_erased(&wdir);
}
