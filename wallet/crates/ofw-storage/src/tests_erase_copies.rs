//! These tests check erase's keychain rules. Erase deletes the store's unlock items once a live
//! item opens the keyring, also when another copy of the store needs the items. Erase never deletes
//! another folder's staging item.

#![forbid(unsafe_code)]

use std::fs;
use std::path::Path;

use ofw_keyslot::{MissingFloor, StoreId};

use crate::keychain::MemoryKeychain;
use crate::keychain::{floor_account, pwslot_account, KeychainBackend, KeychainDomain};
use crate::tests_create::{private_dir, private_file};
use crate::tests_faulty_keychain::{on_nth, Fault, FaultyKeychain, Op};
use crate::tests_lifecycle::{pw, TestDir, T0};
use crate::unlock::{staging_account_for_dir, CreateAuth, WalletProbe};
use crate::wallet_create::create_wallet;
use crate::wallet_dir::{open_with_keychain, open_with_password, probe_wallet};
use crate::wallet_erase::{erase_wallet, EraseWarning};
use crate::{KeychainError, StorageError};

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

/// The other copy then opens only with a password, and this keychain wallet has none.
#[test]
fn erasing_a_copy_deletes_the_keychain_unlock_of_every_copy() {
    let dir = TestDir::new("erase-copy");
    let (original, copy) = (dir.0.join("a"), dir.0.join("b"));
    let mut kc = MemoryKeychain::new();
    let (store, live) = keychain_wallet(&original, &mut kc);
    copy_wallet(&original, &copy);

    erase_wallet(&copy, &mut kc).unwrap();
    assert!(!has(&kc, UNLOCK, &live));
    let floor = floor_account(store);
    assert!(has(&kc, KeychainDomain::VersionFloor, &floor));
    let opened = open_with_keychain(&original, &mut kc, MissingFloor::Refuse);
    assert_eq!(opened.err(), Some(StorageError::NoKeychainSlot));
}

/// Names another slot of the live item's store. The last hex digit always differs, because the
/// random slot identifier may end in any digit.
fn other_slot_account(live: &str) -> String {
    let (head, last) = live.split_at(live.len() - 1);
    let other = if last == "f" { "e" } else { "f" };
    format!("{head}{other}")
}

#[test]
fn erase_without_a_live_item_keeps_the_store_items() {
    let dir = TestDir::new("erase-no-proof");
    let (wdir, mut kc) = (dir.wallet(), MemoryKeychain::new());
    let (_, live) = keychain_wallet(&wdir, &mut kc);
    let orphan = other_slot_account(&live);
    kc.set(UNLOCK, &orphan, &[0x66; 32]).unwrap();
    kc.delete(UNLOCK, &live).unwrap();

    erase_wallet(&wdir, &mut kc).unwrap();
    assert!(has(&kc, UNLOCK, &orphan));
}

/// Models a create that committed and then stopped before the promotion. Only the folder's
/// staging item holds the keychain secret.
fn unpromoted_wallet(wdir: &Path, kc: &mut MemoryKeychain) -> String {
    let (_, live) = keychain_wallet(wdir, kc);
    let staging = staging_account_for_dir(wdir).unwrap();
    let secret = kc.get(UNLOCK, &live).unwrap().unwrap();
    kc.set(UNLOCK, &staging, secret.as_bytes()).unwrap();
    kc.delete(UNLOCK, &live).unwrap();
    staging
}

/// The staging item of the folder's old path belongs to another folder.
#[test]
fn erase_keeps_the_staging_item_of_a_moved_folder() {
    let dir = TestDir::new("erase-moved");
    let (before, after) = (dir.0.join("before"), dir.0.join("after"));
    let mut kc = MemoryKeychain::new();
    let old_staging = unpromoted_wallet(&before, &mut kc);
    fs::rename(&before, &after).unwrap();

    erase_wallet(&after, &mut kc).unwrap();
    assert!(has(&kc, UNLOCK, &old_staging));
}

/// The app warns before it erases a wallet with a keychain unlock, because every copy shares the
/// keychain items.
#[test]
fn probe_names_the_warning_before_an_erase_of_a_keychain_wallet() {
    let dir = TestDir::new("erase-warning");
    let (keychain, password) = (dir.0.join("keychain"), dir.0.join("password"));
    let mut kc = MemoryKeychain::new();
    keychain_wallet(&keychain, &mut kc);
    let pass = pw("correct-horse-warning-1");
    let auth = CreateAuth::Password {
        typed: &pass,
        retyped: &pass,
    };
    drop(create_wallet(&password, auth, &mut kc, T0).unwrap());

    let warned = probe_wallet(&keychain, &kc).unwrap().erase_warning();
    assert_eq!(warned, Some(EraseWarning::OtherCopiesLoseKeychainUnlock));
    assert_eq!(probe_wallet(&password, &kc).unwrap().erase_warning(), None);
    assert_eq!(WalletProbe::Empty.erase_warning(), None);
}

/// Creates a wallet whose staging deletion fails once, leaving `staging.<hash>` in the keychain
/// next to the promoted `pwslot` item.
fn create_leaving_staging(
    wdir: &Path,
    auth: CreateAuth<'_>,
    inner: MemoryKeychain,
) -> (StoreId, String, MemoryKeychain) {
    let staging_del = |op, _, acct: &str| op == Op::Delete && acct.starts_with("staging.");
    let locked = || Fault::Fail(KeychainError::AuthFailed);
    let mut kc = FaultyKeychain::new(inner, on_nth(1, staging_del, locked));
    let w = create_wallet(wdir, auth, &mut kc, T0).unwrap();
    assert_eq!(w.keychain_cleanup_issue(), Some(KeychainError::AuthFailed));
    let store = w.store_id();
    drop(w);
    let live = kc
        .inner
        .list_accounts(UNLOCK)
        .unwrap()
        .into_iter()
        .find(|acct| acct.starts_with("pwslot."))
        .expect("live pwslot");
    (store, live, kc.inner)
}

/// Runs the failed-staging-delete -> copy -> erase-copy -> open-original sequence and checks that
/// keychain unlock stays gone and the leftover staging item is deleted.
fn assert_copy_erase_beats_leftover_staging(dir: &Path, auth: CreateAuth<'_>) -> MemoryKeychain {
    let (original, copy) = (dir.join("a"), dir.join("b"));
    let (store, live, mut kc) = create_leaving_staging(&original, auth, MemoryKeychain::new());
    let staging = staging_account_for_dir(&original).unwrap();
    assert!(has(&kc, UNLOCK, &live) && has(&kc, UNLOCK, &staging));
    copy_wallet(&original, &copy);

    erase_wallet(&copy, &mut kc).unwrap();
    let floor = floor_account(store);
    assert!(!has(&kc, UNLOCK, &live) && has(&kc, KeychainDomain::VersionFloor, &floor));
    assert!(has(&kc, UNLOCK, &staging));

    let probed = probe_wallet(&original, &kc).unwrap();
    let no_kc = matches!(
        probed,
        WalletProbe::Locked {
            has_keychain_unlock: false,
            has_fallback_password: None,
            ..
        }
    );
    assert!(no_kc && probed.erase_warning().is_none(), "{probed:?}");

    let opened = open_with_keychain(&original, &mut kc, MissingFloor::Refuse);
    assert_eq!(opened.err(), Some(StorageError::NoKeychainSlot));
    assert!(!has(&kc, UNLOCK, &live) && !has(&kc, UNLOCK, &staging));
    kc
}

#[test]
fn erasing_a_copy_blocks_keychain_unlock_even_after_a_failed_staging_delete() {
    let dir = TestDir::new("erase-copy-staging");
    let kc_only = dir.0.join("kc-only");
    fs::create_dir(&kc_only).unwrap();
    assert_copy_erase_beats_leftover_staging(&kc_only, CreateAuth::Keychain);

    let fallback = dir.0.join("fallback");
    fs::create_dir(&fallback).unwrap();
    let pass = pw("correct-horse-fallback-copy-1");
    let auth = CreateAuth::KeychainWithPasswordFallback {
        typed: &pass,
        retyped: &pass,
    };
    let mut kc = assert_copy_erase_beats_leftover_staging(&fallback, auth);
    open_with_password(&fallback.join("a"), &pass, &mut kc, MissingFloor::Refuse)
        .expect("fallback password still opens the original");
}

#[test]
fn a_copy_taken_during_promotion_warns_before_resuming_erase() {
    let tmp = TestDir::new("pending-copy");
    let (original, copy) = (tmp.wallet(), tmp.0.join("copy"));
    let (from, to) = (original.clone(), copy.clone());
    let staging = |op, _, acct: &str| op == Op::Delete && acct.starts_with("staging.");
    let snapshot = move || {
        copy_wallet(&from, &to);
        Fault::Pass
    };
    let mut kc = FaultyKeychain::new(MemoryKeychain::new(), on_nth(1, staging, snapshot));
    drop(create_wallet(&original, CreateAuth::Keychain, &mut kc, T0).unwrap());
    let mut kc = kc.inner;
    drop(open_with_keychain(&original, &mut kc, MissingFloor::Refuse).unwrap());
    let probe = probe_wallet(&copy, &kc).unwrap();
    assert_eq!(probe, WalletProbe::ErasePending);
    assert_eq!(
        probe.erase_warning(),
        Some(EraseWarning::OtherCopiesLoseKeychainUnlock)
    );

    erase_wallet(&copy, &mut kc).unwrap();
    let reopened = open_with_keychain(&original, &mut kc, MissingFloor::Refuse);
    assert_eq!(reopened.err(), Some(StorageError::NoKeychainSlot));
}
