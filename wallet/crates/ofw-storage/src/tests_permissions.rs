//! Tests for the refusal of a wallet folder whose mode changed, and for the repair after consent.

#![forbid(unsafe_code)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use ofw_keyslot::MissingFloor;

use crate::fault::plan::{self, Mode};
use crate::keychain::MemoryKeychain;
use crate::tests_lifecycle::{TestDir, T0};
use crate::unlock::CreateAuth;
use crate::wallet_create::create_wallet;
use crate::wallet_dir::{open_with_keychain, probe_wallet, repair_wallet_permissions};
use crate::wallet_erase::erase_wallet;
use crate::StorageError;

fn set_mode(path: &Path, mode: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

fn mode(path: &Path) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & 0o7777
}

/// Modes that keep every owner bit, so the repair may clear the other bits.
const SHARED: [u32; 5] = [0o755, 0o750, 0o701, 0o777, 0o1700];
/// Modes without an owner bit. Only the user restores such a mode, with `chmod 700`.
const OWNER_CHANGED: [u32; 8] = [0o500, 0o300, 0o100, 0o600, 0o400, 0o644, 0o200, 0o000];

/// Lists a folder's entries with their contents, so that a test can tell that nothing changed.
fn snapshot(dir: &Path) -> Vec<(String, Option<Vec<u8>>)> {
    let mut entries: Vec<_> = (fs::read_dir(dir).unwrap())
        .map(|entry| {
            let entry = entry.unwrap();
            let bytes = entry
                .path()
                .is_file()
                .then(|| fs::read(entry.path()).unwrap());
            (entry.file_name().to_string_lossy().into_owned(), bytes)
        })
        .collect();
    entries.sort();
    entries
}

#[test]
fn open_probe_and_erase_refuse_a_wallet_folder_whose_mode_changed() {
    let dir = TestDir::new("perm-refuse");
    let (wdir, mut kc) = (dir.wallet(), MemoryKeychain::new());
    drop(create_wallet(&wdir, CreateAuth::Keychain, &mut kc, T0).unwrap());
    let before = snapshot(&wdir);
    for changed in SHARED.into_iter().chain(OWNER_CHANGED) {
        set_mode(&wdir, changed);
        let refused = Err(StorageError::PermissionsChanged);
        let opened = open_with_keychain(&wdir, &mut kc, MissingFloor::Refuse).map(drop);
        assert_eq!(opened, refused, "open at {changed:o}");
        assert_eq!(
            probe_wallet(&wdir, &kc).map(drop),
            refused,
            "probe at {changed:o}"
        );
        assert_eq!(
            erase_wallet(&wdir, &mut kc),
            refused,
            "erase at {changed:o}"
        );
        assert_eq!(mode(&wdir), changed);
    }
    set_mode(&wdir, 0o700);
    assert_eq!(snapshot(&wdir), before);
}

/// The app shows the error, so the error names the user's fix.
#[test]
fn the_refusal_names_the_users_fix() {
    let shown = StorageError::PermissionsChanged.to_string();
    assert!(shown.contains("chmod 700"), "{shown}");
}

#[test]
fn the_repair_clears_shared_and_special_bits_and_the_wallet_opens_again() {
    let dir = TestDir::new("perm-repair");
    let (wdir, mut kc) = (dir.wallet(), MemoryKeychain::new());
    drop(create_wallet(&wdir, CreateAuth::Keychain, &mut kc, T0).unwrap());
    for changed in SHARED.into_iter().chain([0o700]) {
        set_mode(&wdir, changed);
        repair_wallet_permissions(&wdir).unwrap_or_else(|e| panic!("{changed:o}: {e:?}"));
        assert_eq!(mode(&wdir), 0o700, "after {changed:o}");
        drop(open_with_keychain(&wdir, &mut kc, MissingFloor::Refuse).unwrap());
    }
}

/// Storage never adds an owner bit. The repair refuses, and the folder keeps its mode.
#[test]
fn the_repair_leaves_owner_bits_to_the_user() {
    let dir = TestDir::new("perm-repair-owner");
    let (wdir, mut kc) = (dir.wallet(), MemoryKeychain::new());
    drop(create_wallet(&wdir, CreateAuth::Keychain, &mut kc, T0).unwrap());
    for changed in OWNER_CHANGED {
        set_mode(&wdir, changed);
        let repaired = repair_wallet_permissions(&wdir);
        assert_eq!(
            repaired,
            Err(StorageError::PermissionsChanged),
            "{changed:o}"
        );
        assert_eq!(mode(&wdir), changed);
    }
    set_mode(&wdir, 0o700);
}

/// The repair only takes bits away, so a folder without a wallet needs no proof. A crashed create
/// can leave such a folder before its mode fix.
#[test]
fn the_repair_also_clears_a_folder_without_a_wallet() {
    let dir = TestDir::new("perm-empty");
    let wdir = dir.wallet();
    fs::create_dir(&wdir).unwrap();
    set_mode(&wdir, 0o755);
    repair_wallet_permissions(&wdir).unwrap();
    assert_eq!(mode(&wdir), 0o700);
}

/// The durability model requires a directory sync before reporting a mode change durable.
#[test]
fn repair_syncs_the_wallet_folder_before_reporting_success() {
    let dir = TestDir::new("perm-sync");
    let wdir = dir.wallet();
    fs::create_dir(&wdir).unwrap();
    set_mode(&wdir, 0o755);
    plan::arm(None);
    repair_wallet_permissions(&wdir).unwrap();
    let calls = plan::disarm();
    assert_eq!(calls, ["flock", "fchmod", "fstat", "sync"]);

    set_mode(&wdir, 0o755);
    plan::arm(Some((calls.len() - 1, Mode::FailOnce)));
    let err = repair_wallet_permissions(&wdir).unwrap_err();
    plan::disarm();
    assert!(matches!(err, StorageError::Io("chmod_dir", _)), "{err:?}");

    plan::arm(None);
    repair_wallet_permissions(&wdir).unwrap();
    assert_eq!(plan::disarm(), ["flock", "sync"]);
}
