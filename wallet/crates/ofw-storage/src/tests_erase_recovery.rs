//! Regression tests for erase's proof of ownership, its record and the directory it leaves.

#![forbid(unsafe_code)]

use std::path::Path;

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
