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
use crate::unlock::{CreateAuth, WalletProbe};
use crate::wallet_create::create_wallet;
use crate::wallet_dir::probe_wallet;
use crate::wallet_erase::erase_wallet;

/// Marks the child process that runs the body.
const CHILD: &str = "OFW_STORAGE_UMASK_CHILD";
/// Clears the owner's read bit and every group and other bit.
const RESTRICTIVE_UMASK: &str = "0477";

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

/// Runs `body` in a child copy of the test binary whose umask is [`RESTRICTIVE_UMASK`]. The child
/// runs only `test`, which calls this function again and so reaches `body`.
pub(crate) fn in_restrictive_umask(test: &str, body: impl FnOnce()) {
    if std::env::var_os(CHILD).is_some() {
        return body();
    }
    let script = format!("umask {RESTRICTIVE_UMASK} && exec \"$0\" \"$@\"");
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
