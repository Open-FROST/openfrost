//! Tests for the refusal of a wallet folder whose mode changed, and for the repair after consent.

#![forbid(unsafe_code)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use ofw_keyslot::MissingFloor;

use crate::keychain::MemoryKeychain;
use crate::tests_create::{private_dir, private_file};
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
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}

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
    for changed in [0o755, 0o750, 0o701, 0o500] {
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

#[test]
fn the_repair_sets_the_private_mode_and_the_wallet_opens_again() {
    let dir = TestDir::new("perm-repair");
    let (wdir, mut kc) = (dir.wallet(), MemoryKeychain::new());
    drop(create_wallet(&wdir, CreateAuth::Keychain, &mut kc, T0).unwrap());
    set_mode(&wdir, 0o755);
    repair_wallet_permissions(&wdir).unwrap();
    assert_eq!(mode(&wdir), 0o700);
    drop(open_with_keychain(&wdir, &mut kc, MissingFloor::Refuse).unwrap());
    repair_wallet_permissions(&wdir).unwrap();
    assert_eq!(mode(&wdir), 0o700);
}

#[test]
fn the_repair_refuses_a_folder_without_a_wallet() {
    let dir = TestDir::new("perm-empty");
    let wdir = dir.wallet();
    fs::create_dir(&wdir).unwrap();
    set_mode(&wdir, 0o755);
    assert_eq!(
        repair_wallet_permissions(&wdir),
        Err(StorageError::NotFound)
    );
    assert_eq!(mode(&wdir), 0o755);
}

#[test]
fn create_sets_a_found_folder_without_owner_write_to_the_private_mode() {
    let dir = TestDir::new("perm-create");
    let mut kc = MemoryKeychain::new();
    let (empty, leftovers) = (dir.0.join("empty"), dir.0.join("leftovers"));
    fs::create_dir(&empty).unwrap();
    private_dir(&leftovers);
    let state = private_dir(&leftovers.join("state-00000000000000AB"));
    private_file(&state.join("state"), b"sealed leftover");
    for found in [&empty, &leftovers] {
        set_mode(found, 0o500);
        drop(create_wallet(found, CreateAuth::Keychain, &mut kc, T0).unwrap());
        assert_eq!(mode(found), 0o700);
    }
    assert!(!state.exists());
}
