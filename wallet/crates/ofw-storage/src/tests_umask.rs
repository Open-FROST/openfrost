//! Checks that wallet files and folders get exact modes under a restrictive umask. The umask is
//! process-wide, so the test runs its body in a child copy of the test binary.

#![forbid(unsafe_code)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

use crate::erase_record::write_erase_record;
use crate::keychain::MemoryKeychain;
use crate::root::HardenedRoot;
use crate::tests_lifecycle::{TestDir, T0};
use crate::tests_permissions::SEARCH_ONLY_OPENS;
use crate::unlock::{CreateAuth, WalletProbe};
use crate::wallet_create::create_wallet;
use crate::wallet_dir::probe_wallet;
use crate::wallet_erase::erase_wallet;
use crate::StorageError;

/// Marks the child process that runs the body.
const CHILD: &str = "OFW_STORAGE_UMASK_CHILD";
/// Clears owner bits and every group and other bit, but a new folder still opens. On macOS the
/// owner's search bit suffices for the open, so the umask also clears the owner's read bit.
const RESTRICTIVE_UMASK: &str = if SEARCH_ONLY_OPENS { "0477" } else { "0377" };
/// Clears the owner's read and search bits, so no system opens a new folder.
const HIDING_UMASK: &str = "0577";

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

/// Creates a wallet, writes an erase record, and checks that probe and erase read the record.
fn child_body() {
    let dir = TestDir::new("umask");
    // The umask also narrows the test's own parent folder, which the user picks in real use.
    fs::set_permissions(&dir.0, fs::Permissions::from_mode(0o700)).unwrap();
    let (wdir, mut kc) = (dir.wallet(), MemoryKeychain::new());
    drop(create_wallet(&wdir, CreateAuth::Keychain, &mut kc, T0).expect("create"));
    let mode = fs::metadata(&wdir).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o700);
    assert_exact_modes(&wdir);
    let root = HardenedRoot::open_existing(wdir.clone()).unwrap();
    write_erase_record(&root).expect("erase record");
    drop(root);
    assert_exact_modes(&wdir);
    assert_eq!(probe_wallet(&wdir, &kc), Ok(WalletProbe::ErasePending));
    erase_wallet(&wdir, &mut kc).expect("erase");
}

#[test]
fn wallet_files_keep_their_modes_under_a_restrictive_umask() {
    let test = "tests_umask::wallet_files_keep_their_modes_under_a_restrictive_umask";
    in_restrictive_umask(test, child_body);
}

#[test]
fn create_refuses_a_umask_that_hides_a_new_folder() {
    let test = "tests_umask::create_refuses_a_umask_that_hides_a_new_folder";
    in_umask(HIDING_UMASK, test, || {
        let dir = TestDir::new("umask-hides");
        fs::set_permissions(&dir.0, fs::Permissions::from_mode(0o700)).unwrap();
        let (wdir, mut kc) = (dir.wallet(), MemoryKeychain::new());
        let created = create_wallet(&wdir, CreateAuth::Keychain, &mut kc, T0);
        assert_eq!(created.err(), Some(StorageError::RestrictiveUmask));
        assert!(
            fs::symlink_metadata(&wdir).is_err(),
            "create left its folder"
        );
    });
}

/// Runs `body` in a child copy of the test binary whose umask is [`RESTRICTIVE_UMASK`].
pub(crate) fn in_restrictive_umask(test: &str, body: impl FnOnce()) {
    in_umask(RESTRICTIVE_UMASK, test, body);
}

/// Runs `body` in a child copy of the test binary whose umask is `umask`. The child runs only
/// `test`, which calls this function again and so reaches `body`.
fn in_umask(umask: &str, test: &str, body: impl FnOnce()) {
    if std::env::var_os(CHILD).is_some() {
        return body();
    }
    let script = format!("umask {umask} && exec \"$0\" \"$@\"");
    let out = Command::new("/bin/sh")
        .args(["-c", &script])
        .arg(std::env::current_exe().unwrap())
        .args(["--exact", test, "--include-ignored", "--test-threads=1"])
        .env(CHILD, "1")
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout) + String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "child failed:\n{text}");
    assert!(text.contains("1 passed"), "child ran no test:\n{text}");
}
