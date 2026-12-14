//! Tests for a floor that another copy raises while this copy opens. The raise keeps the higher
//! floor, and the open or the erase then treats this copy as stale.

#![forbid(unsafe_code)]

use ofw_keyslot::MissingFloor;

use crate::keychain::{KeychainBackend, KeychainDomain, MemoryKeychain};
use crate::tests_faulty_keychain::{Fault, FaultyKeychain, Op};
use crate::tests_lifecycle::{TestDir, T0};
use crate::unlock::CreateAuth;
use crate::wallet_create::create_wallet;
use crate::wallet_dir::open_with_keychain;
use crate::wallet_erase::erase_wallet;
use crate::StorageError;

/// The generation that another copy commits while this copy opens.
const NEWER: u64 = 3;

/// `Store::open` reads the floor three times before the floor raise reads the floor.
const READS_BEFORE_THE_RAISE: usize = 3;

/// Makes a keychain wallet at generation 1, and returns a keychain whose floor reads show the
/// newer generation from the raise's read on.
fn wallet_whose_floor_rises(dir: &TestDir) -> FaultyKeychain {
    let mut inner = MemoryKeychain::new();
    drop(create_wallet(&dir.wallet(), CreateAuth::Keychain, &mut inner, T0).unwrap());
    let mut reads = 0;
    FaultyKeychain::new(inner, move |op, domain, _| {
        if op != Op::Get || domain != KeychainDomain::VersionFloor {
            return Fault::Pass;
        }
        reads += 1;
        match reads > READS_BEFORE_THE_RAISE {
            true => Fault::Value(NEWER.to_le_bytes().to_vec()),
            false => Fault::Pass,
        }
    })
}

#[test]
fn an_open_refuses_a_copy_whose_floor_rose_during_the_open() {
    let dir = TestDir::new("floor-rises-open");
    let mut kc = wallet_whose_floor_rises(&dir);
    let opened = open_with_keychain(&dir.wallet(), &mut kc, MissingFloor::Refuse);
    assert_eq!(opened.err(), Some(StorageError::BelowFloor));
}

/// The registry proof stays out of this test, so only the live item can prove ownership.
#[test]
fn an_erase_keeps_the_items_when_the_floor_rose_during_its_proof() {
    let dir = TestDir::new("floor-rises-erase");
    let mut kc = wallet_whose_floor_rises(&dir);
    let dirs = KeychainDomain::Directories;
    for account in kc.inner.list_accounts(dirs).unwrap() {
        kc.inner.delete(dirs, &account).unwrap();
    }
    erase_wallet(&dir.wallet(), &mut kc).expect("erase of the stale copy");
    let items = kc
        .inner
        .list_accounts(KeychainDomain::UnlockSecret)
        .unwrap();
    assert!(
        items.iter().any(|item| item.starts_with("pwslot.")),
        "the newer copy's item went: {items:?}"
    );
}
