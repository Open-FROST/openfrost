//! Regression tests for the resumable erase record and authenticated keychain item deletion.

#![forbid(unsafe_code)]

use std::fs;
use std::io::ErrorKind;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use ofw_keyslot::MissingFloor;

use crate::keychain::{pwslot_account, KeychainBackend, KeychainDomain, MemoryKeychain};
use crate::tests_erase_recovery::assert_erased;
use crate::tests_faulty_keychain::{Fault, FaultyKeychain, Op};
use crate::tests_lifecycle::{pw, TestDir, T0};
use crate::unlock::{CreateAuth, WalletProbe};
use crate::wallet_create::create_wallet;
use crate::wallet_dir::{open_with_keychain, open_with_password, probe_wallet};
use crate::wallet_erase::erase_wallet;
use crate::{KeychainError, StorageError};

fn keychain_wallet(wdir: &Path, kc: &mut MemoryKeychain) -> String {
    let w = create_wallet(wdir, CreateAuth::Keychain, kc, T0).unwrap();
    pwslot_account(w.store_id(), w.slot_ids().unwrap()[0])
}

fn has_item(kc: &MemoryKeychain, acct: &str) -> bool {
    kc.get(KeychainDomain::UnlockSecret, acct)
        .unwrap()
        .is_some()
}

fn write_private(path: &Path, bytes: &[u8]) {
    fs::write(path, bytes).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
}

fn state_dir(wdir: &Path) -> PathBuf {
    fs::read_dir(wdir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| {
            p.file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .starts_with("state-")
        })
        .unwrap()
}

fn assert_refuses_all_but_erase(wdir: &Path, kc: &mut MemoryKeychain) {
    assert_eq!(probe_wallet(wdir, kc), Ok(WalletProbe::ErasePending));
    let opened = open_with_keychain(wdir, kc, MissingFloor::Refuse);
    assert_eq!(opened.err(), Some(StorageError::ErasePending));
    let pass = pw("correct-horse-erase-1");
    let opened = open_with_password(wdir, &pass, kc, MissingFloor::Refuse);
    assert_eq!(opened.err(), Some(StorageError::ErasePending));
    let created = create_wallet(wdir, CreateAuth::Keychain, kc, T0);
    assert_eq!(created.err(), Some(StorageError::ErasePending));
}

#[test]
fn erasing_a_forged_copy_keeps_the_live_wallets_keychain_items() {
    let dir = TestDir::new("erase-forged");
    let (live, forged, mut kc) = (dir.wallet(), dir.0.join("forged"), MemoryKeychain::new());
    let acct = keychain_wallet(&live, &mut kc);
    fs::create_dir(&forged).unwrap();
    fs::set_permissions(&forged, fs::Permissions::from_mode(0o700)).unwrap();
    let mut bytes = fs::read(live.join("keyring")).unwrap();
    *bytes.last_mut().unwrap() ^= 0x01;
    write_private(&forged.join("keyring"), &bytes);

    erase_wallet(&forged, &mut kc).expect("erase the forged directory");
    assert_erased(&forged);
    assert!(has_item(&kc, &acct));
    open_with_keychain(&live, &mut kc, MissingFloor::Refuse).expect("live wallet still opens");
}

#[test]
fn an_interrupted_erase_is_reported_and_resumes_from_its_record() {
    let dir = TestDir::new("erase-resume");
    let (wdir, mut kc) = (dir.wallet(), MemoryKeychain::new());
    let acct = keychain_wallet(&wdir, &mut kc);
    write_private(&wdir.join("erase"), b"OFERASE1");
    assert_refuses_all_but_erase(&wdir, &mut kc);
    erase_wallet(&wdir, &mut kc).expect("resume with an intact keyring");
    assert_erased(&wdir);
    assert!(!has_item(&kc, &acct));

    keychain_wallet(&wdir, &mut kc);
    write_private(&wdir.join("erase"), b"OFERASE1");
    kc.clear();
    let len = fs::metadata(wdir.join("keyring")).unwrap().len();
    write_private(&wdir.join("keyring"), &vec![0; len as usize]);
    assert_refuses_all_but_erase(&wdir, &mut kc);
    erase_wallet(&wdir, &mut kc).expect("resume with a wiped keyring");
    assert_erased(&wdir);
}

#[test]
fn a_failed_erase_keeps_its_record_until_a_retry_finishes() {
    let dir = TestDir::new("erase-stray");
    let (wdir, mut kc) = (dir.wallet(), MemoryKeychain::new());
    keychain_wallet(&wdir, &mut kc);
    let stray = state_dir(&wdir).join(".DS_Store");
    write_private(&stray, b"finder");

    let err = erase_wallet(&wdir, &mut kc).unwrap_err();
    assert_eq!(
        err,
        StorageError::Io("erase_wallet", ErrorKind::DirectoryNotEmpty)
    );
    assert_eq!(fs::read(&stray).unwrap(), b"finder");
    assert_refuses_all_but_erase(&wdir, &mut kc);
    fs::remove_file(&stray).unwrap();
    erase_wallet(&wdir, &mut kc).expect("retry finishes the erase");
    assert_erased(&wdir);
}

#[test]
fn erase_records_itself_before_deleting_keychain_items() {
    let dir = TestDir::new("erase-kc-fail");
    let (wdir, mut kc) = (dir.wallet(), MemoryKeychain::new());
    let acct = keychain_wallet(&wdir, &mut kc);
    let target = acct.clone();
    let mut faulty = FaultyKeychain::new(kc, move |op, _, account| match op {
        Op::Delete if account == target => Fault::Fail(KeychainError::AuthFailed),
        _ => Fault::Pass,
    });

    let err = erase_wallet(&wdir, &mut faulty).unwrap_err();
    assert_eq!(err, StorageError::Keychain(KeychainError::AuthFailed));
    let mut kc = faulty.inner;
    assert!(has_item(&kc, &acct));
    assert!(wdir.join("keyring").exists());
    assert_refuses_all_but_erase(&wdir, &mut kc);
    erase_wallet(&wdir, &mut kc).expect("retry deletes the item and the files");
    assert_erased(&wdir);
    assert!(!has_item(&kc, &acct));
}

#[test]
fn an_invalid_erase_record_is_reported_and_never_read_as_an_erase() {
    let dir = TestDir::new("erase-invalid");
    let (wdir, mut kc) = (dir.wallet(), MemoryKeychain::new());
    keychain_wallet(&wdir, &mut kc);
    write_private(&wdir.join("erase"), b"OFERASE2");
    let invalid = Some(StorageError::Io("erase_record", ErrorKind::InvalidData));
    assert_eq!(probe_wallet(&wdir, &kc).err(), invalid);
    let opened = open_with_keychain(&wdir, &mut kc, MissingFloor::Refuse);
    assert_eq!(opened.err(), invalid);
    let created = create_wallet(&wdir, CreateAuth::Keychain, &mut kc, T0);
    assert_eq!(created.err(), invalid);
    assert_eq!(erase_wallet(&wdir, &mut kc).err(), invalid);

    fs::remove_file(wdir.join("erase")).unwrap();
    open_with_keychain(&wdir, &mut kc, MissingFloor::Refuse).expect("the wallet stays whole");
}

/// The record check reads an owned single-link regular file without group or other bits. A
/// `0400` record thus counts, and other content in a `0400` file is reported.
#[test]
fn a_0400_erase_record_counts_and_other_content_in_it_is_reported() {
    let dir = TestDir::new("erase-0400");
    let (wdir, mut kc) = (dir.wallet(), MemoryKeychain::new());
    keychain_wallet(&wdir, &mut kc);
    let record = wdir.join("erase");
    let write_0400 = |content: &[u8]| {
        let _ = fs::remove_file(&record);
        write_private(&record, content);
        fs::set_permissions(&record, fs::Permissions::from_mode(0o400)).unwrap();
    };
    write_0400(b"OFERASE2");
    let invalid = Err(StorageError::Io("erase_record", ErrorKind::InvalidData));
    assert_eq!(probe_wallet(&wdir, &kc), invalid);
    write_0400(b"OFERASE1");
    assert_eq!(probe_wallet(&wdir, &kc), Ok(WalletProbe::ErasePending));
    erase_wallet(&wdir, &mut kc).expect("the erase finishes");
    assert_erased(&wdir);
}

#[test]
fn erase_deletes_the_authenticating_item_last_so_a_retry_can_finish() {
    let dir = TestDir::new("erase-order");
    let (wdir, mut kc) = (dir.wallet(), MemoryKeychain::new());
    let live = keychain_wallet(&wdir, &mut kc);
    let store_hex = live.split('.').nth(1).unwrap().to_owned();
    let orphan = format!("pwslot.{store_hex}.{}", "f".repeat(32));
    kc.set(KeychainDomain::UnlockSecret, &orphan, &[7; 32])
        .unwrap();
    let target = orphan.clone();
    let mut faulty = FaultyKeychain::new(kc, move |op, _, account| match op {
        Op::Delete if account == target => Fault::Fail(KeychainError::AuthFailed),
        _ => Fault::Pass,
    });

    assert!(erase_wallet(&wdir, &mut faulty).is_err());
    let mut kc = faulty.inner;
    assert!(has_item(&kc, &live));
    erase_wallet(&wdir, &mut kc).expect("the live item authenticates the retry");
    assert!(!has_item(&kc, &orphan));
    assert!(!has_item(&kc, &live));
}
