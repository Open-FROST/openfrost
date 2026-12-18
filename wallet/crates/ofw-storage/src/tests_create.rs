//! Tests for create's folder rule and its rollback. Create takes only an absent or empty folder,
//! and a failed create erases what it wrote under its erase record.

#![forbid(unsafe_code)]

use std::fs;
use std::io::ErrorKind;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use ofw_keyslot::{ChangeCause, ChangeError};

use crate::fault::plan::{self, Mode};
use crate::fs_unix::has_time_machine_exclusion_fd;
use crate::keychain::{KeychainBackend, KeychainDomain, MemoryKeychain};
use crate::layout::{ERASE_FILE, ERASE_RECORD, ERASE_TEMP_FILE};
use crate::tests_faulty_keychain::{on_nth, Fault, FaultyKeychain, Op};
use crate::tests_lifecycle::{pw, TestDir, T0};
use crate::unlock::{CreateAuth, WalletProbe};
use crate::wallet_create::create_wallet;
use crate::wallet_dir::probe_wallet;
use crate::wallet_erase::erase_wallet;
use crate::{KeychainError, StorageError};

pub(crate) fn private_dir(path: &Path) -> PathBuf {
    fs::create_dir(path).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
    path.to_path_buf()
}

pub(crate) fn private_file(path: &Path, bytes: &[u8]) {
    fs::write(path, bytes).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
}

fn unlock_items(kc: &MemoryKeychain) -> Vec<String> {
    kc.list_accounts(KeychainDomain::UnlockSecret).unwrap()
}

fn entries(wdir: &Path) -> usize {
    fs::read_dir(wdir).unwrap().count()
}

/// Lists entries that refuse a create, each with its bytes, or `None` for a folder.
const REFUSED: [(&str, Option<&[u8]>); 6] = [
    ("notes.txt", Some(b"user data")),
    ("keyring.tmp", Some(b"half-written keyring")),
    ("state-00000000000000AB", None),
    (ERASE_TEMP_FILE, None),
    ("keyring", Some(b"another wallet")),
    (ERASE_FILE, Some(ERASE_RECORD)),
];

fn refusal(name: &str) -> StorageError {
    match name {
        "keyring" => StorageError::AlreadyExists,
        ERASE_FILE => StorageError::ErasePending,
        _ => StorageError::Io("create_dir", ErrorKind::DirectoryNotEmpty),
    }
}

#[test]
fn create_refuses_a_folder_with_any_entry_and_leaves_the_entry() {
    let dir = TestDir::new("create-entries");
    let mut kc = MemoryKeychain::new();
    for (name, bytes) in REFUSED {
        let wdir = private_dir(&dir.0.join(format!("wallet-{name}")));
        match bytes {
            Some(bytes) => private_file(&wdir.join(name), bytes),
            None => drop(private_dir(&wdir.join(name))),
        }
        let err = create_wallet(&wdir, CreateAuth::Keychain, &mut kc, T0).unwrap_err();
        assert_eq!(err, refusal(name), "{name}");
        assert_eq!(entries(&wdir), 1, "{name}");
        assert!(wdir.join(name).exists(), "{name}");
    }
    assert!(unlock_items(&kc).is_empty());
}

/// A crash in create's record write leaves `erase.tmp`, and the next record write replaces the
/// file.
#[test]
fn create_takes_a_folder_that_holds_only_a_crashed_record_write() {
    let dir = TestDir::new("create-record-temp");
    let wdir = private_dir(&dir.wallet());
    private_file(&wdir.join(ERASE_TEMP_FILE), b"OFER");
    drop(create_wallet(&wdir, CreateAuth::Keychain, &mut MemoryKeychain::new(), T0).unwrap());
    assert!(!wdir.join(ERASE_TEMP_FILE).exists());
}

/// Returns the numbered calls of a keychain create without faults.
fn keychain_create_calls() -> Vec<&'static str> {
    let dir = TestDir::new("create-trace");
    plan::arm(None);
    let created = create_wallet(
        &dir.wallet(),
        CreateAuth::Keychain,
        &mut MemoryKeychain::new(),
        T0,
    );
    let calls = plan::disarm();
    drop(created.unwrap());
    calls
}

/// A crash after the commit leaves create's record. The probe then names the erase, and the
/// erase removes the new wallet.
#[test]
fn a_crashed_create_leaves_an_erase_that_removes_the_new_wallet() {
    let commit = keychain_create_calls()
        .iter()
        .rposition(|op| *op == "rename");
    let dir = TestDir::new("create-crash");
    let (wdir, mut kc) = (dir.wallet(), MemoryKeychain::new());
    plan::arm(Some((commit.unwrap() + 1, Mode::Crash)));
    let created = create_wallet(&wdir, CreateAuth::Keychain, &mut kc, T0);
    plan::disarm();
    assert!(created.is_err());
    assert_eq!(probe_wallet(&wdir, &kc), Ok(WalletProbe::ErasePending));
    erase_wallet(&wdir, &mut kc).unwrap();
    assert_eq!(entries(&wdir), 0);
    assert!(unlock_items(&kc).is_empty());
}

fn mode(path: &Path) -> u32 {
    fs::symlink_metadata(path).unwrap().permissions().mode() & 0o777
}

fn excluded(path: &Path) -> bool {
    has_time_machine_exclusion_fd(&fs::File::open(path).unwrap()).unwrap()
}

/// Erase keeps the new store's floor item, like every other erase.
#[test]
fn a_failed_create_leaves_a_found_folder_empty_private_and_excluded() {
    let dir = TestDir::new("create-found");
    let (wdir, mut kc) = (dir.wallet(), MemoryKeychain::new());
    fs::create_dir(&wdir).unwrap();
    fs::set_permissions(&wdir, fs::Permissions::from_mode(0o755)).unwrap();
    let (one, two) = (pw("correct-horse-first-3"), pw("correct-horse-second-3"));
    let auth = CreateAuth::KeychainWithPasswordFallback {
        typed: &one,
        retyped: &two,
    };
    let err = create_wallet(&wdir, auth, &mut kc, T0).unwrap_err();
    let mismatch = ChangeError::NotCommitted(ChangeCause::EnrollmentFailed);
    assert_eq!(err, StorageError::KeyslotChange(mismatch));
    assert_eq!((entries(&wdir), mode(&wdir)), (0, 0o700));
    assert_eq!(excluded(&wdir), cfg!(target_os = "macos"));
    assert!(unlock_items(&kc).is_empty());
    let floors = kc.list_accounts(KeychainDomain::VersionFloor).unwrap();
    assert_eq!(floors.len(), 1);
}

/// A failed sync after the record's rename still leaves the record, so create rolls back. The
/// exclusion comes before the record, so the found folder stays out of backups.
#[test]
fn a_failed_record_sync_leaves_a_found_folder_excluded() {
    let dir = TestDir::new("create-record-sync");
    let (wdir, trace, mut kc) = (dir.wallet(), dir.0.join("trace"), MemoryKeychain::new());
    for found in [&wdir, &trace] {
        fs::create_dir(found).unwrap();
        fs::set_permissions(found, fs::Permissions::from_mode(0o755)).unwrap();
    }
    plan::arm(None);
    drop(create_wallet(&trace, CreateAuth::Keychain, &mut kc, T0).unwrap());
    let rename = plan::disarm()
        .iter()
        .position(|op| *op == "rename")
        .unwrap();
    plan::arm(Some((rename + 1, Mode::FailOnce)));
    let created = create_wallet(&wdir, CreateAuth::Keychain, &mut kc, T0).map(drop);
    plan::disarm();
    assert!(
        matches!(created, Err(StorageError::Io("erase_record", _))),
        "{created:?}"
    );
    assert_eq!((entries(&wdir), mode(&wdir)), (0, 0o700));
    assert_eq!(excluded(&wdir), cfg!(target_os = "macos"));
}

#[test]
fn a_fallback_create_whose_reauthentication_fails_rolls_back() {
    let dir = TestDir::new("create-reauth");
    let wdir = dir.wallet();
    let pwslot_get = |op, _, account: &str| op == Op::Get && account.starts_with("pwslot.");
    let hook = on_nth(2, pwslot_get, || Fault::Fail(KeychainError::AuthFailed));
    let mut kc = FaultyKeychain::new(MemoryKeychain::new(), hook);
    let pass = pw("correct-horse-fallback-2");
    let auth = CreateAuth::KeychainWithPasswordFallback {
        typed: &pass,
        retyped: &pass,
    };
    let err = create_wallet(&wdir, auth, &mut kc, T0).unwrap_err();
    assert_eq!(err, StorageError::Keychain(KeychainError::AuthFailed));
    assert!(!wdir.exists());
    assert!(unlock_items(&kc.inner).is_empty());
}

#[test]
fn create_removes_the_directory_it_made_when_a_later_step_fails() {
    let dir = TestDir::new("create-made-dir");
    let mut kc = MemoryKeychain::new();
    let failures = [(3, "sync_parent"), (4, "erase_record"), (5, "create_dir")];
    for (at, op) in failures {
        let wdir = dir.0.join(op);
        plan::arm(Some((at, Mode::FailOnce)));
        let err = create_wallet(&wdir, CreateAuth::Keychain, &mut kc, T0).unwrap_err();
        assert_eq!(
            plan::disarm()[..=at],
            ["mkdir", "lstat", "flock", "sync", "read", "readdir"][..=at]
        );
        assert!(
            matches!(err, StorageError::Io(failed, _) if failed == op),
            "{err:?}"
        );
        assert!(!wdir.exists(), "{op}");
    }
}

#[test]
fn create_leaves_a_new_directory_that_it_could_not_lock() {
    let dir = TestDir::new("create-unlocked-dir");
    let (wdir, mut kc) = (dir.wallet(), MemoryKeychain::new());
    plan::arm(Some((2, Mode::FailOnce)));
    let err = create_wallet(&wdir, CreateAuth::Keychain, &mut kc, T0).unwrap_err();
    assert_eq!(plan::disarm()[..3], ["mkdir", "lstat", "flock"]);
    assert!(matches!(err, StorageError::Io("lock", _)));
    assert_eq!(entries(&wdir), 0);
    create_wallet(&wdir, CreateAuth::Keychain, &mut kc, T0).unwrap();
}

/// A create can stop after its `mkdir` and before the sync of the parent. Only the page cache may
/// then hold the folder's entry, so the next create syncs the parent before any write.
#[test]
fn create_syncs_the_parent_of_a_found_folder() {
    let dir = TestDir::new("create-found-sync");
    let (wdir, mut kc) = (dir.wallet(), MemoryKeychain::new());
    plan::arm(Some((3, Mode::Crash)));
    let err = create_wallet(&wdir, CreateAuth::Keychain, &mut kc, T0).unwrap_err();
    assert_eq!(plan::disarm()[..4], ["mkdir", "lstat", "flock", "sync"]);
    assert!(matches!(err, StorageError::Io("sync_parent", _)), "{err:?}");
    assert_eq!(entries(&wdir), 0);
    plan::arm(None);
    let created = create_wallet(&wdir, CreateAuth::Keychain, &mut kc, T0);
    assert_eq!(plan::disarm()[..2], ["flock", "sync"]);
    drop(created.unwrap());
}
