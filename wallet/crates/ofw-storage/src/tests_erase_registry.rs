//! These tests check the folder registry. Erase keeps the items that another copy needs, proves
//! ownership through the registry, and deletes a moved folder's staging item.

#![forbid(unsafe_code)]

use std::fs;
use std::path::Path;

use ofw_keyslot::{MissingFloor, StoreId};

use crate::keychain::MemoryKeychain;
use crate::keychain::{floor_account, pwslot_account, KeychainBackend, KeychainDomain};
use crate::tests_create::{private_dir, private_file};
use crate::tests_lifecycle::{TestDir, T0};
use crate::unlock::{staging_account_for_dir, CreateAuth};
use crate::wallet_create::create_wallet;
use crate::wallet_dir::open_with_keychain;
use crate::wallet_erase::erase_wallet;

const UNLOCK: KeychainDomain = KeychainDomain::UnlockSecret;

/// Creates a keychain wallet and returns its store and its live item's account.
fn keychain_wallet(wdir: &Path, kc: &mut MemoryKeychain) -> (StoreId, String) {
    let w = create_wallet(wdir, CreateAuth::Keychain, kc, T0).unwrap();
    (
        w.store_id(),
        pwslot_account(w.store_id(), w.slot_ids().unwrap()[0]),
    )
}

/// Copies a wallet's files into a new private folder, like a copy in the Finder.
fn copy_wallet(from: &Path, to: &Path) {
    private_dir(to);
    for entry in fs::read_dir(from).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_owned();
        if path.is_dir() {
            let copied = private_dir(&to.join(&name));
            for file in fs::read_dir(&path).unwrap() {
                let file = file.unwrap().path();
                private_file(
                    &copied.join(file.file_name().unwrap()),
                    &fs::read(&file).unwrap(),
                );
            }
        } else {
            private_file(&to.join(name), &fs::read(&path).unwrap());
        }
    }
}

fn has(kc: &MemoryKeychain, domain: KeychainDomain, account: &str) -> bool {
    kc.get(domain, account).unwrap().is_some()
}

fn registrations(kc: &MemoryKeychain) -> Vec<String> {
    kc.list_accounts(KeychainDomain::Directories).unwrap()
}

#[test]
fn erasing_a_copy_keeps_the_items_that_the_other_copy_needs() {
    let dir = TestDir::new("registry-copy");
    let (original, copy, opened) = (dir.0.join("a"), dir.0.join("b"), dir.0.join("c"));
    let mut kc = MemoryKeychain::new();
    let (store, live) = keychain_wallet(&original, &mut kc);
    copy_wallet(&original, &copy);
    copy_wallet(&original, &opened);
    drop(open_with_keychain(&opened, &mut kc, MissingFloor::Refuse).unwrap());
    assert_eq!(registrations(&kc).len(), 2);

    erase_wallet(&copy, &mut kc).unwrap();
    erase_wallet(&opened, &mut kc).unwrap();
    assert!(has(&kc, UNLOCK, &live));
    assert_eq!(registrations(&kc).len(), 1);
    drop(open_with_keychain(&original, &mut kc, MissingFloor::Refuse).unwrap());

    erase_wallet(&original, &mut kc).unwrap();
    assert!(!has(&kc, UNLOCK, &live));
    assert!(registrations(&kc).is_empty());
    assert!(has(
        &kc,
        KeychainDomain::VersionFloor,
        &floor_account(store)
    ));
}

#[test]
fn the_registry_proves_ownership_of_a_folder_whose_items_no_longer_open() {
    let dir = TestDir::new("registry-proof");
    let (wdir, mut kc) = (dir.wallet(), MemoryKeychain::new());
    let (_, live) = keychain_wallet(&wdir, &mut kc);
    let orphan = format!("{}{}", &live[..live.len() - 1], "f");
    kc.set(UNLOCK, &orphan, &[0x66; 32]).unwrap();
    kc.delete(UNLOCK, &live).unwrap();

    erase_wallet(&wdir, &mut kc).unwrap();
    assert!(!has(&kc, UNLOCK, &orphan));
    assert!(registrations(&kc).is_empty());
}

/// Models a create that committed and then stopped before the registration and the promotion.
/// Only the folder's staging item holds the keychain secret.
fn unpromoted_unregistered_wallet(wdir: &Path, kc: &mut MemoryKeychain) -> String {
    let (store, live) = keychain_wallet(wdir, kc);
    let staging = staging_account_for_dir(wdir).unwrap();
    let secret = kc.get(UNLOCK, &live).unwrap().unwrap();
    kc.set(UNLOCK, &staging, secret.as_bytes()).unwrap();
    kc.delete(UNLOCK, &live).unwrap();
    for account in registrations(kc) {
        assert!(account.starts_with(&format!("dirs.{}.", store.to_hex())));
        kc.delete(KeychainDomain::Directories, &account).unwrap();
    }
    staging
}

#[test]
fn erase_deletes_a_moved_folders_staging_item_whose_secret_opens_the_keyring() {
    let dir = TestDir::new("registry-moved");
    let (before, after) = (dir.0.join("before"), dir.0.join("after"));
    let mut kc = MemoryKeychain::new();
    let old_staging = unpromoted_unregistered_wallet(&before, &mut kc);
    let unrelated = "staging.unrelated-folder";
    kc.set(UNLOCK, unrelated, &[0x77; 32]).unwrap();
    fs::rename(&before, &after).unwrap();

    erase_wallet(&after, &mut kc).unwrap();
    assert!(!has(&kc, UNLOCK, &old_staging));
    assert!(has(&kc, UNLOCK, unrelated));
}
