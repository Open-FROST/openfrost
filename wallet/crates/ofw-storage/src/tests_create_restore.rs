//! These regression tests cover the restore of a found folder after a definite create failure.

#![forbid(unsafe_code)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use crate::fault::plan::{self, Mode};
use crate::fs_unix::{exclude_from_time_machine_fd, has_time_machine_exclusion_fd};
use crate::keychain::MemoryKeychain;
use crate::tests_lifecycle::{pw, TestDir, T0};
use crate::unlock::CreateAuth;
use crate::wallet_create::create_wallet;

/// Runs a password create with mismatched entries in a new `0755` folder under one fault plan.
/// An `excluded` folder carries the backup exclusion before create runs.
fn failed_password_create(
    dir: &TestDir,
    name: &str,
    excluded: bool,
    target: Option<usize>,
) -> Vec<&'static str> {
    let wdir = dir.0.join(name);
    fs::create_dir(&wdir).unwrap();
    fs::set_permissions(&wdir, fs::Permissions::from_mode(0o755)).unwrap();
    if excluded {
        exclude_from_time_machine_fd(&fs::File::open(&wdir).unwrap()).unwrap();
    }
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

pub(crate) fn position(calls: &[&str], op: &str) -> usize {
    calls.iter().position(|&call| call == op).unwrap()
}

fn mode(path: &Path) -> u32 {
    fs::symlink_metadata(path).unwrap().permissions().mode() & 0o777
}

fn excluded(path: &Path) -> bool {
    has_time_machine_exclusion_fd(&fs::File::open(path).unwrap()).unwrap()
}

#[test]
fn a_failed_exclusion_removal_still_restores_the_mode() {
    let dir = TestDir::new("create-restore-mode");
    let calls = failed_password_create(&dir, "plain", false, None);
    let at = position(&calls, "removexattr");
    failed_password_create(&dir, "faulted", false, Some(at));
    assert_eq!(mode(&dir.0.join("faulted")), 0o755);
}

#[test]
fn restore_keeps_away_from_an_exclusion_that_create_did_not_add() {
    let dir = TestDir::new("create-restore-xattr");
    let calls = failed_password_create(&dir, "plain", false, None);
    let at = position(&calls, "setxattr");
    let calls = failed_password_create(&dir, "faulted", false, Some(at));
    assert!(!calls.contains(&"removexattr"), "{calls:?}");
    assert_eq!(mode(&dir.0.join("faulted")), 0o755);
}

#[cfg(target_os = "macos")]
#[test]
fn each_exclusion_write_has_its_point_and_a_found_exclusion_survives_a_failed_create() {
    let dir = TestDir::new("create-restore-found-xattr");
    let calls = failed_password_create(&dir, "plain", true, None);
    let writes: Vec<usize> = (0..calls.len())
        .filter(|&i| calls[i] == "setxattr")
        .collect();
    assert_eq!(writes.len(), 2, "{calls:?}");
    for at in writes {
        let name = format!("faulted-{at}");
        let calls = failed_password_create(&dir, &name, true, Some(at));
        assert!(!calls.contains(&"removexattr"), "{calls:?}");
        assert!(excluded(&dir.0.join(&name)));
        assert_eq!(mode(&dir.0.join(&name)), 0o755);
    }
}

#[test]
fn a_failed_listing_keeps_the_folder_private_until_the_next_create() {
    let dir = TestDir::new("create-restore-listing");
    let calls = failed_password_create(&dir, "plain", false, None);
    let at = position(&calls, "readdir");
    failed_password_create(&dir, "faulted", false, Some(at));
    let wdir = dir.0.join("faulted");
    assert_eq!(mode(&wdir), 0o700);
    assert_eq!(excluded(&wdir), cfg!(target_os = "macos"));
    drop(create_wallet(&wdir, CreateAuth::Keychain, &mut MemoryKeychain::new(), T0).unwrap());
}
