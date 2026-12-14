//! Regression tests for interrupted creation, rollback ownership and directory restoration.

#![forbid(unsafe_code)]

use std::fs;
use std::io::ErrorKind;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use ofw_keyslot::{ChangeCause, ChangeError, MissingFloor};

use crate::fault::plan::{self, Mode};
use crate::keychain::{KeychainBackend, KeychainDomain, MemoryKeychain};
use crate::tests_faulty_keychain::{on_nth, Fault, FaultyKeychain, Op};
use crate::tests_lifecycle::{pw, TestDir, T0};
use crate::unlock::CreateAuth;
use crate::wallet_create::create_wallet;
use crate::wallet_dir::open_with_keychain;
use crate::{Incomplete, KeychainError, StorageError};

pub(crate) fn private_dir(path: &Path) -> PathBuf {
    fs::create_dir(path).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
    path.to_path_buf()
}

pub(crate) fn private_file(path: &Path, bytes: &[u8]) {
    fs::write(path, bytes).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
}

fn plant_creation_leftovers(wdir: &Path) -> PathBuf {
    private_dir(wdir);
    private_file(&wdir.join("keyring.tmp"), b"half-written keyring");
    let leftover = private_dir(&wdir.join("state-00000000000000AB"));
    private_file(&leftover.join("state"), b"sealed leftover");
    private_file(&leftover.join("state.tmp"), b"staged leftover");
    leftover
}

#[test]
fn create_sweeps_the_leftovers_of_an_interrupted_create() {
    let dir = TestDir::new("create-leftovers");
    let (wdir, mut kc) = (dir.wallet(), MemoryKeychain::new());
    let leftover = plant_creation_leftovers(&wdir);
    create_wallet(&wdir, CreateAuth::Keychain, &mut kc, T0).expect("create over leftovers");
    assert!(!leftover.exists());
    assert!(wdir.join("keyring").exists());
}

/// Spoils a leftover state directory in one of five ways that the sweep can't clean. Cases 3
/// and 4 make `state.tmp` a hard link, to a file outside or to `state`. A sweep can unlink one
/// link and leave the other link alone with its inode.
fn spoil_leftover(case: usize, leftover: &Path) {
    let staged = leftover.join("state.tmp");
    let target = match case {
        3 => leftover.parent().unwrap().with_extension("outside"),
        _ => leftover.join("state"),
    };
    if case >= 3 {
        fs::remove_file(&staged).unwrap();
        fs::write(&target, b"another file's bytes").unwrap();
        fs::hard_link(&target, &staged).unwrap();
    }
    let (path, mode) = match case {
        0 | 4 => (leftover.join("state"), 0o400),
        1 | 3 => (staged, 0o000),
        _ => (leftover.to_path_buf(), 0o500),
    };
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

#[test]
fn create_refuses_leftovers_that_its_sweep_cannot_clean() {
    let dir = TestDir::new("create-unsweepable");
    let mut kc = MemoryKeychain::new();
    for case in 0..5 {
        let wdir = dir.0.join(format!("wallet-{case}"));
        let leftover = plant_creation_leftovers(&wdir);
        spoil_leftover(case, &leftover);
        let err = create_wallet(&wdir, CreateAuth::Keychain, &mut kc, T0).unwrap_err();
        let refused = StorageError::Io("create_dir", ErrorKind::DirectoryNotEmpty);
        assert_eq!(err, refused, "case {case}");
        assert!(wdir.join("keyring.tmp").exists(), "case {case}");
        fs::set_permissions(&leftover, fs::Permissions::from_mode(0o700)).unwrap();
    }
}

#[test]
fn create_refuses_entries_that_no_interrupted_create_makes() {
    let dir = TestDir::new("create-foreign");
    let mut kc = MemoryKeychain::new();
    let foreign = [
        "notes.txt",
        "state-backup",
        "keyring.tmp",
        "state-00000000000000AB/.DS_Store",
    ];
    for (index, name) in foreign.iter().enumerate() {
        let wdir = dir.0.join(format!("wallet-{index}"));
        plant_creation_leftovers(&wdir);
        fs::remove_file(wdir.join("keyring.tmp")).unwrap();
        match *name {
            "state-backup" | "keyring.tmp" => drop(private_dir(&wdir.join(name))),
            _ => private_file(&wdir.join(name), b"user data"),
        }
        let err = create_wallet(&wdir, CreateAuth::Keychain, &mut kc, T0).unwrap_err();
        assert_eq!(
            err,
            StorageError::Io("create_dir", ErrorKind::DirectoryNotEmpty)
        );
        assert!(wdir.join(name).exists());
        assert!(wdir.join("state-00000000000000AB/state").exists());
    }
}

fn unlock_items(kc: &MemoryKeychain) -> Vec<String> {
    kc.list_accounts(KeychainDomain::UnlockSecret).unwrap()
}

#[test]
fn create_keeps_a_keyring_that_appeared_while_it_ran() {
    let dir = TestDir::new("create-appeared");
    let wdir = dir.wallet();
    let planted = wdir.join("keyring");
    let plant = planted.clone();
    let floor_get = |op, domain, _: &str| op == Op::Get && domain == KeychainDomain::VersionFloor;
    let hook = on_nth(2, floor_get, move || {
        private_file(&plant, b"another process's keyring");
        Fault::Pass
    });
    let mut kc = FaultyKeychain::new(MemoryKeychain::new(), hook);

    let err = create_wallet(&wdir, CreateAuth::Keychain, &mut kc, T0).unwrap_err();
    assert_eq!(err, StorageError::AlreadyExists);
    assert_eq!(fs::read(&planted).unwrap(), b"another process's keyring");
    assert!(unlock_items(&kc.inner).is_empty());
}

#[test]
fn fallback_keeps_the_committed_wallet_when_reauthentication_fails() {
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
    let unadded = Incomplete::FallbackPassword;
    assert_eq!(err, StorageError::CreatedIncomplete(unadded));
    let mut kc = kc.inner;
    open_with_keychain(&wdir, &mut kc, MissingFloor::Refuse).expect("keychain wallet stays");
}

fn wide_dir(dir: &TestDir) -> PathBuf {
    let wdir = dir.wallet();
    fs::create_dir(&wdir).unwrap();
    fs::set_permissions(&wdir, fs::Permissions::from_mode(0o755)).unwrap();
    wdir
}

fn assert_untouched_wide_dir(wdir: &Path) {
    let mode = fs::symlink_metadata(wdir).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o755);
    assert_eq!(fs::read_dir(wdir).unwrap().count(), 0);
    #[cfg(target_os = "macos")]
    assert!(crate::fs_unix::read_time_machine_xattr(&fs::File::open(wdir).unwrap()).is_err());
}

#[test]
fn a_failed_create_gives_an_existing_directory_back_its_mode_and_backups() {
    let dir = TestDir::new("create-restore");
    let (wdir, mut kc) = (wide_dir(&dir), MemoryKeychain::new());
    let (one, two) = (pw("correct-horse-first-3"), pw("correct-horse-second-3"));
    let mismatch = ChangeError::NotCommitted(ChangeCause::EnrollmentFailed);

    let auth = CreateAuth::Password {
        typed: &one,
        retyped: &two,
    };
    let err = create_wallet(&wdir, auth, &mut kc, T0).unwrap_err();
    assert_eq!(err, StorageError::KeyslotChange(mismatch));
    assert_untouched_wide_dir(&wdir);

    let auth = CreateAuth::KeychainWithPasswordFallback {
        typed: &one,
        retyped: &two,
    };
    let err = create_wallet(&wdir, auth, &mut kc, T0).unwrap_err();
    assert_eq!(err, StorageError::KeyslotChange(mismatch));
    assert_untouched_wide_dir(&wdir);
}

#[test]
fn create_removes_the_directory_it_made_when_a_later_step_fails() {
    let dir = TestDir::new("create-made-dir");
    let mut kc = MemoryKeychain::new();
    for (at, op) in [(2, "stat_dir"), (3, "sync_parent")] {
        let wdir = dir.0.join(op);
        plan::arm(Some((at, Mode::FailOnce)));
        let err = create_wallet(&wdir, CreateAuth::Keychain, &mut kc, T0).unwrap_err();
        assert_eq!(
            plan::disarm()[..=at],
            ["mkdir", "flock", "fstat", "sync"][..=at]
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
    plan::arm(Some((1, Mode::FailOnce)));
    let err = create_wallet(&wdir, CreateAuth::Keychain, &mut kc, T0).unwrap_err();
    assert_eq!(plan::disarm()[..2], ["mkdir", "flock"]);
    assert!(matches!(err, StorageError::Io("lock", _)));
    assert!(fs::read_dir(&wdir).unwrap().next().is_none());
    create_wallet(&wdir, CreateAuth::Keychain, &mut kc, T0).unwrap();
}

/// Runs a password create with mismatched entries in a new `0755` directory under one fault plan.
fn failed_password_create(dir: &TestDir, name: &str, target: Option<usize>) -> Vec<&'static str> {
    let wdir = dir.0.join(name);
    fs::create_dir(&wdir).unwrap();
    fs::set_permissions(&wdir, fs::Permissions::from_mode(0o755)).unwrap();
    let (one, two) = (pw("correct-horse-first-6"), pw("correct-horse-second-6"));
    let auth = CreateAuth::Password {
        typed: &one,
        retyped: &two,
    };
    plan::arm(target.map(|at| (at, Mode::FailOnce)));
    let created = create_wallet(&wdir, auth, &mut MemoryKeychain::new(), T0);
    let calls = plan::disarm();
    assert!(created.is_err());
    calls
}

fn position(calls: &[&str], op: &str) -> usize {
    calls.iter().position(|&call| call == op).unwrap()
}

fn mode(path: &Path) -> u32 {
    fs::symlink_metadata(path).unwrap().permissions().mode() & 0o777
}

#[test]
fn a_failed_exclusion_removal_still_restores_the_mode() {
    let dir = TestDir::new("create-restore-mode");
    let calls = failed_password_create(&dir, "plain", None);
    let at = position(&calls, "removexattr");
    failed_password_create(&dir, "faulted", Some(at));
    assert_eq!(mode(&dir.0.join("faulted")), 0o755);
}

#[test]
fn restore_keeps_away_from_an_exclusion_that_create_did_not_add() {
    let dir = TestDir::new("create-restore-xattr");
    let calls = failed_password_create(&dir, "plain", None);
    let at = position(&calls, "setxattr");
    let calls = failed_password_create(&dir, "faulted", Some(at));
    assert!(!calls.contains(&"removexattr"), "{calls:?}");
    assert_eq!(mode(&dir.0.join("faulted")), 0o755);
}

/// Returns the numbered calls of a keychain create over planted leftovers.
fn create_over_leftovers(wdir: &Path, target: Option<usize>) -> Vec<&'static str> {
    plant_creation_leftovers(wdir);
    plan::arm(target.map(|at| (at, Mode::FailOnce)));
    let created = create_wallet(wdir, CreateAuth::Keychain, &mut MemoryKeychain::new(), T0);
    let calls = plan::disarm();
    assert_eq!(created.is_ok(), target.is_none(), "{created:?}");
    calls
}

#[cfg(target_os = "macos")]
#[test]
fn leftovers_that_a_failed_sweep_keeps_stay_out_of_backups() {
    let dir = TestDir::new("create-sweep-excluded");
    let wipe = position(
        &create_over_leftovers(&dir.0.join("baseline"), None),
        "wipe",
    );
    let wdir = dir.wallet();
    create_over_leftovers(&wdir, Some(wipe));
    let fd = fs::File::open(&wdir).unwrap();
    assert!(crate::fs_unix::has_time_machine_exclusion_fd(&fd).unwrap());
    assert!(wdir.join("state-00000000000000AB").exists());
}
