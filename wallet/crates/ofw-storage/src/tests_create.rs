//! Regression tests for interrupted creation, rollback ownership and keychain enrollment.

#![forbid(unsafe_code)]

use std::fs;
use std::io::ErrorKind;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use crate::keychain::MemoryKeychain;
use crate::tests_lifecycle::{TestDir, T0};
use crate::unlock::CreateAuth;
use crate::wallet_create::create_wallet;
use crate::StorageError;

fn private_dir(path: &Path) -> PathBuf {
    fs::create_dir(path).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
    path.to_path_buf()
}

fn private_file(path: &Path, bytes: &[u8]) {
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

#[test]
fn create_refuses_entries_that_no_interrupted_create_makes() {
    let dir = TestDir::new("create-foreign");
    let mut kc = MemoryKeychain::new();
    for (index, name) in ["notes.txt", "state-backup", "keyring.tmp"]
        .iter()
        .enumerate()
    {
        let wdir = dir.0.join(format!("wallet-{index}"));
        plant_creation_leftovers(&wdir);
        fs::remove_file(wdir.join("keyring.tmp")).unwrap();
        match *name {
            "notes.txt" => private_file(&wdir.join(name), b"user data"),
            _ => drop(private_dir(&wdir.join(name))),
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
