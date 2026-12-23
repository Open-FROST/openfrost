//! Checks create under umasks. A umask that clears an owner bit refuses create, and any other
//! umask gives exact modes without a mode change. The umask is process-wide, so each check runs
//! in a child copy of the test binary.

#![forbid(unsafe_code)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::fault::plan;
use crate::keychain::MemoryKeychain;
use crate::tests_create::private_dir;
use crate::tests_lifecycle::{TestDir, T0};
use crate::unlock::CreateAuth;
use crate::wallet_create::create_wallet;
use crate::wallet_erase::erase_wallet;
use crate::StorageError;

/// Marks the child process that runs the body, and holds the child's umask.
const CHILD: &str = "OFW_STORAGE_UMASK_CHILD";
/// Holds the path of a wallet that the parent made for the child.
const WALLET: &str = "OFW_STORAGE_UMASK_WALLET";
/// Each of these umasks clears one owner bit of every new entry.
pub(crate) const NARROWING_UMASKS: [&str; 3] = ["0477", "0277", "0177"];
/// Clears no bit, so only the modes that create asks for limit new entries.
const OPEN_UMASK: &str = "0000";

/// Asserts `0700` on every folder and `0600` on every file under `dir`.
fn assert_exact_modes(dir: &Path) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let meta = fs::symlink_metadata(&path).unwrap();
        let expected = if meta.is_dir() { 0o700 } else { 0o600 };
        let mode = meta.permissions().mode() & 0o777;
        assert_eq!(mode, expected, "{}", path.display());
        if meta.is_dir() {
            assert_exact_modes(&path);
        }
    }
}

/// Makes a test folder that the umask doesn't narrow, as the folder that the user picks.
fn test_dir(label: &str) -> TestDir {
    let dir = TestDir::new(label);
    fs::set_permissions(&dir.0, fs::Permissions::from_mode(0o700)).unwrap();
    dir
}

/// Creates and erases a wallet, and checks every mode without a single mode change.
fn exact_modes_body() {
    let dir = test_dir("umask-open");
    let (wdir, mut kc) = (dir.wallet(), MemoryKeychain::new());
    plan::arm(None);
    drop(create_wallet(&wdir, CreateAuth::Keychain, &mut kc, T0).expect("create"));
    let calls = plan::disarm();
    assert!(!calls.contains(&"fchmod"), "{calls:?}");
    let mode = fs::metadata(&wdir).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o700);
    assert_exact_modes(&wdir);
    erase_wallet(&wdir, &mut kc).expect("erase");
}

#[test]
fn an_open_umask_gives_exact_modes_without_a_mode_change() {
    let test = "tests_umask::an_open_umask_gives_exact_modes_without_a_mode_change";
    in_umask(OPEN_UMASK, test, exact_modes_body);
}

/// A new folder fails its mode check. In a found folder the record's `erase.tmp` fails its check.
/// A umask that clears only the owner's search bit fails at the first state folder instead.
/// Create leaves no new folder and a found folder empty.
fn refused_body() {
    let dir = test_dir("umask-narrow");
    let mut kc = MemoryKeychain::new();
    let (made, found) = (dir.wallet(), private_dir(&dir.0.join("found")));
    for wdir in [&made, &found] {
        plan::arm_watching(None, Some(wdir.clone()));
        let created = create_wallet(wdir, CreateAuth::Keychain, &mut kc, T0);
        let calls = plan::disarm_calls();
        crate::tests_crash_targets::check_changes(&calls, None);
        if wdir == &made {
            use crate::tests_crash_targets::{check, PARENT};
            check(
                &calls,
                &[PARENT],
                "remove made folder under restrictive umask",
            );
        }
        assert_eq!(created.err(), Some(StorageError::RestrictiveUmask));
    }
    assert!(!made.exists(), "create left its folder");
    assert_eq!(fs::read_dir(&found).unwrap().count(), 0);
}

#[test]
fn create_refuses_a_umask_that_clears_an_owner_bit() {
    let test = "tests_umask::create_refuses_a_umask_that_clears_an_owner_bit";
    for umask in NARROWING_UMASKS {
        in_umask(umask, test, refused_body);
    }
}

/// Runs `body` in a child copy of the test binary whose umask is `umask`. The child runs only
/// `test`, which calls this function again and so reaches `body`.
fn in_umask(umask: &str, test: &str, body: impl FnOnce()) {
    match is_child() {
        true => body(),
        false => run_child(umask, test, None),
    }
}

/// Reports whether this process is a child that runs a body.
pub(crate) fn is_child() -> bool {
    std::env::var_os(CHILD).is_some()
}

/// Returns the child's umask.
pub(crate) fn child_umask() -> u32 {
    u32::from_str_radix(&std::env::var(CHILD).unwrap(), 8).unwrap()
}

/// Returns the wallet that the parent made for the child.
pub(crate) fn wallet_of_parent() -> PathBuf {
    PathBuf::from(std::env::var_os(WALLET).unwrap())
}

/// Runs the test `test` in a child copy of the test binary whose umask is `umask`. The child
/// finds `wallet` through [`wallet_of_parent`].
pub(crate) fn run_child(umask: &str, test: &str, wallet: Option<&Path>) {
    let script = format!("umask {umask} && exec \"$0\" \"$@\"");
    let mut child = Command::new("/bin/sh");
    child
        .args(["-c", &script])
        .arg(std::env::current_exe().unwrap());
    child.args(["--exact", test, "--include-ignored", "--test-threads=1"]);
    if let Some(wallet) = wallet {
        child.env(WALLET, wallet);
    }
    let out = child.env(CHILD, umask).output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout) + String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "umask {umask}: child failed:\n{text}");
    assert!(
        text.contains("1 passed"),
        "umask {umask}: child ran no test:\n{text}"
    );
}
