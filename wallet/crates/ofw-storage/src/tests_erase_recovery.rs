//! Regression tests for erase's proof of ownership, its record and the directory it leaves.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use crate::fault::plan::{self, Mode};
use crate::keychain::{floor_account, KeychainBackend, KeychainDomain, MemoryKeychain};
use crate::layout::{ERASE_FILE, ERASE_RECORD, KEYRING_FILE};
use crate::tests_create::private_file;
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

/// Leaves a keychain wallet with a found record and no unlock item. A crash during an erase can
/// leave such a wallet.
fn resumable_wallet(wdir: &Path) -> MemoryKeychain {
    let mut kc = MemoryKeychain::new();
    keychain_wallet(wdir, &mut kc);
    for acct in unlock_items(&kc) {
        kc.delete(KeychainDomain::UnlockSecret, &acct).unwrap();
    }
    let record = wdir.join("erase");
    fs::write(&record, b"OFERASE1").unwrap();
    fs::set_permissions(&record, fs::Permissions::from_mode(0o600)).unwrap();
    kc
}

/// Reads every file under `dir`, byte for byte.
fn files(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut found = BTreeMap::new();
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        match path.is_dir() {
            true => found.extend(files(&path)),
            false => drop(found.insert(path.clone(), fs::read(&path).unwrap())),
        }
    }
    found
}

/// A crash can leave a record that only the page cache holds. A resumed erase syncs the keyring,
/// the record and the folder before anything goes. Each failed sync stops the erase with every
/// file kept. The wallet has no live keychain item, so the proof of ownership syncs nothing.
#[test]
fn a_resumed_erase_syncs_its_record_before_the_first_wipe() {
    let dir = TestDir::new("erase-resume-sync");
    let (twin, wdir) = (dir.0.join("twin"), dir.wallet());
    let mut kc = resumable_wallet(&twin);
    plan::arm(None);
    erase_wallet(&twin, &mut kc).unwrap();
    let calls = plan::disarm();
    let removes = |op: &&str| ["wipe", "unlink"].contains(op);
    let first_removal = calls.iter().position(removes).unwrap();
    let syncs: Vec<_> = (0..first_removal).filter(|&i| calls[i] == "sync").collect();
    assert_eq!(syncs.len(), 3, "keyring, record and folder: {calls:?}");
    let mut kc = resumable_wallet(&wdir);
    let before = files(&wdir);
    for at in syncs {
        plan::arm(Some((at, Mode::FailOnce)));
        let erased = erase_wallet(&wdir, &mut kc);
        assert_eq!(plan::disarm().len(), at + 1);
        assert!(erased.is_err(), "the erase ignored its failed sync");
        assert!(files(&wdir) == before, "the erase changed files too early");
    }
}

/// A copied record may have no durable bytes, even when its name is already visible.
#[test]
fn copied_record_requires_both_barriers_before_any_erase_work() {
    let tmp = TestDir::new("copied-record");
    let (dir, mut kc) = (tmp.wallet(), MemoryKeychain::new());
    keychain_wallet(&dir, &mut kc);
    private_file(&dir.join(ERASE_FILE), ERASE_RECORD);
    let before = files(&dir);
    let accounts = unlock_items(&kc);
    let prefix = ["flock", "read", "read", "sync"];
    for (offset, name) in [ERASE_FILE, "."].into_iter().enumerate() {
        let at = prefix.len() + offset;
        plan::arm_watching(Some((at, Mode::FailOnce)), Some(dir.clone()));
        let result = erase_wallet(&dir, &mut kc);
        let calls = plan::disarm_calls();
        assert!(result.is_err());
        assert_eq!(calls.len(), at + 1);
        assert_eq!(calls[at].synced.as_deref(), Some(Path::new(name)));
        assert_eq!(files(&dir), before);
        assert_eq!(unlock_items(&kc), accounts);
    }
    erase_wallet(&dir, &mut kc).unwrap();
    assert_erased(&dir);
}

#[test]
fn recorded_erase_refuses_magic_that_a_zero_wipe_cannot_make() {
    let dir = TestDir::new("bad-magic");
    let (wdir, mut kc) = (dir.wallet(), MemoryKeychain::new());
    keychain_wallet(&wdir, &mut kc);
    private_file(&wdir.join(ERASE_FILE), ERASE_RECORD);
    let path = wdir.join(KEYRING_FILE);
    let mut bytes = fs::read(&path).unwrap();
    let accounts = unlock_items(&kc);
    assert_eq!(accounts.len(), 1);
    for head in [b"OFK2", b"O\0K2", b"\0FKO"] {
        bytes[..head.len()].copy_from_slice(head);
        fs::write(&path, &bytes).unwrap();
        assert!(matches!(
            erase_wallet(&wdir, &mut kc),
            Err(crate::StorageError::KeyslotStart(_))
        ));
        assert_eq!(fs::read(&path).unwrap(), bytes);
        assert_eq!(unlock_items(&kc), accounts);
        assert_eq!(probe_wallet(&wdir, &kc), Ok(WalletProbe::ErasePending));
    }
}

/// Fails erase's first sync and checks that erase stops at `keyring` with nothing changed.
fn assert_keyring_sync_blocks_erase(dir: &Path, kc: &mut MemoryKeychain) {
    let at = ["flock", "read", "read"].len();
    let before = files(dir);
    let accounts = unlock_items(kc);
    plan::arm_watching(Some((at, Mode::FailOnce)), Some(dir.to_path_buf()));
    let result = erase_wallet(dir, kc);
    let calls = plan::disarm_calls();
    assert!(
        matches!(result, Err(crate::StorageError::Io("sync_keyring", _))),
        "{result:?}"
    );
    assert_eq!(calls.len(), at + 1);
    assert_eq!(calls[at].op, "sync");
    assert_eq!(calls[at].synced.as_deref(), Some(Path::new(KEYRING_FILE)));
    assert_eq!(files(dir), before);
    assert_eq!(unlock_items(kc), accounts);
}

/// A copied folder's keyring may exist only in cache. A fresh erase must sync its descriptor
/// before it writes a record. A resumed erase must sync it before it checks ownership or wipes.
#[test]
fn copied_keyring_requires_barrier_before_any_erase_work() {
    let tmp = TestDir::new("copied-keyring");
    let (dir, mut kc) = (tmp.wallet(), MemoryKeychain::new());
    keychain_wallet(&dir, &mut kc);
    assert_keyring_sync_blocks_erase(&dir, &mut kc);
    private_file(&dir.join(ERASE_FILE), ERASE_RECORD);
    assert_keyring_sync_blocks_erase(&dir, &mut kc);
    let mut empty_kc = MemoryKeychain::new();
    assert_keyring_sync_blocks_erase(&dir, &mut empty_kc);
    erase_wallet(&dir, &mut kc).unwrap();
    assert_erased(&dir);
}

/// A folder copied in the middle of an erase can hold a half-wiped keyring that exists only in
/// cache. A torn copy of its first bytes would block every retry.
#[test]
fn copied_half_wiped_keyring_requires_barrier_before_any_erase_work() {
    let tmp = TestDir::new("copied-half-wiped");
    let (dir, mut kc) = (tmp.wallet(), MemoryKeychain::new());
    keychain_wallet(&dir, &mut kc);
    private_file(&dir.join(ERASE_FILE), ERASE_RECORD);
    let keyring = dir.join(KEYRING_FILE);
    let mut bytes = fs::read(&keyring).unwrap();
    bytes[..ofw_keyslot::KEYRING_MAGIC.len()].fill(0);
    fs::write(&keyring, &bytes).unwrap();
    assert_keyring_sync_blocks_erase(&dir, &mut kc);
    erase_wallet(&dir, &mut kc).unwrap();
    assert_erased(&dir);
}
