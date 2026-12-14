//! Crash sweeps under a restrictive umask, which clears the owner's read bit of every new entry.
//! Each new entry then gets its own numbered `fchmod`, and the sweeps stop and fail that call
//! too. The umask is process-wide, so each sweep runs in a child copy of the test binary.

#![forbid(unsafe_code)]

use std::fs;
use std::os::unix::fs::PermissionsExt;

use crate::fault::plan;
use crate::keychain::MemoryKeychain;
use crate::tests_crash::every_call_of;
use crate::tests_crash_fixtures::Erase;
use crate::tests_crash_scenario::{Create, Dir};
use crate::tests_lifecycle::{TestDir, T0};
use crate::tests_umask::in_restrictive_umask;
use crate::unlock::CreateAuth;
use crate::wallet_create::create_wallet;

/// Checks that the umask reached the child. A create there numbers a mode fix for the wallet
/// folder, the state folder, `state.tmp` and `keyring.tmp`.
fn assert_mode_fixes() {
    let dir = TestDir::new("umask-fixes");
    fs::set_permissions(&dir.0, fs::Permissions::from_mode(0o700)).unwrap();
    plan::arm(None);
    let created = create_wallet(
        &dir.wallet(),
        CreateAuth::Keychain,
        &mut MemoryKeychain::new(),
        T0,
    );
    let fixes = plan::disarm()
        .into_iter()
        .filter(|op| *op == "fchmod")
        .count();
    drop(created.unwrap());
    assert!(fixes >= 4, "{fixes} mode fixes");
}

#[test]
#[ignore = "full crash sweep: cargo test -p ofw-storage -- --include-ignored every_call_of"]
fn every_call_of_a_keychain_create_under_a_restrictive_umask() {
    let test = "tests_crash_umask::every_call_of_a_keychain_create_under_a_restrictive_umask";
    in_restrictive_umask(test, || {
        assert_mode_fixes();
        every_call_of(Create::Keychain, Dir::New);
    });
}

#[test]
#[ignore = "full crash sweep: cargo test -p ofw-storage -- --include-ignored every_call_of"]
fn every_call_of_an_erase_under_a_restrictive_umask() {
    let test = "tests_crash_umask::every_call_of_an_erase_under_a_restrictive_umask";
    in_restrictive_umask(test, || {
        crate::tests_crash_erase::every_call_of(Erase::Fresh)
    });
}
