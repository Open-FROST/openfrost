//! Tests for wallet entries without an owner bit, which a restrictive umask and a crash leave.
//! The tests also cover a folder that takes the place of the folder that create made.

#![forbid(unsafe_code)]

use std::fs;
use std::io::ErrorKind;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

use crate::fault::plan::{self, Mode};
use crate::keychain::MemoryKeychain;
use crate::layout::KEYRING_TEMP_FILE;
use crate::root::HardenedRoot;
use crate::tests_create::private_dir;
use crate::tests_lifecycle::{TestDir, T0};
use crate::tests_permissions::opens_folder;
use crate::unlock::CreateAuth;
use crate::wallet_create::create_wallet;
use crate::wallet_erase::erase_wallet;
use crate::StorageError;

fn set_mode(path: &Path, mode: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

fn mode(path: &Path) -> u32 {
    fs::symlink_metadata(path).unwrap().mode() & 0o7777
}

/// Writes a file and then gives the file `mode`.
fn file_with_mode(path: &Path, mode: u32) {
    fs::write(path, b"leftover from a restrictive umask").unwrap();
    set_mode(path, mode);
}

/// Adds a state folder with a `state.tmp` and a `state`, and then gives each entry its mode.
fn state_leftover(dir: &Path, name: &str, modes: [u32; 3]) -> PathBuf {
    let state = private_dir(&dir.join(name));
    file_with_mode(&state.join("state.tmp"), modes[1]);
    file_with_mode(&state.join("state"), modes[2]);
    set_mode(&state, modes[0]);
    state
}

/// Lists a folder's entry names in order.
fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<_> = (fs::read_dir(dir).unwrap())
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// A found folder that this system can't open keeps its mode, and create names the open.
#[test]
fn create_takes_a_found_folder_that_the_owner_may_not_list() {
    let dir = TestDir::new("modes-found");
    let mut kc = MemoryKeychain::new();
    for found in [0o300, 0o100, 0o600] {
        let wdir = dir.0.join(format!("found-{found:o}"));
        fs::create_dir(&wdir).unwrap();
        set_mode(&wdir, found);
        let created = create_wallet(&wdir, CreateAuth::Keychain, &mut kc, T0).map(drop);
        if opens_folder(found) {
            created.unwrap_or_else(|e| panic!("{found:o}: {e:?}"));
            assert_eq!(mode(&wdir), 0o700, "{found:o}");
        } else {
            let denied = StorageError::Io("open_dir", ErrorKind::PermissionDenied);
            assert_eq!(created, Err(denied), "{found:o}");
            assert_eq!(mode(&wdir), found);
        }
    }
}

#[test]
fn create_sweeps_leftovers_without_owner_bits() {
    let dir = TestDir::new("modes-leftovers");
    let (wdir, mut kc) = (dir.wallet(), MemoryKeychain::new());
    private_dir(&wdir);
    file_with_mode(&wdir.join(KEYRING_TEMP_FILE), 0o200);
    state_leftover(&wdir, "state-00000000000000AB", [0o300, 0o200, 0o400]);
    state_leftover(&wdir, "state-00000000000000AC", [0o700, 0o000, 0o400]);
    drop(create_wallet(&wdir, CreateAuth::Keychain, &mut kc, T0).unwrap());
    assert_eq!(names(&wdir), ["keyring", "state-0000000000000001"]);
}

#[test]
fn erase_wipes_leftovers_without_owner_bits() {
    let dir = TestDir::new("modes-erase");
    let (wdir, mut kc) = (dir.wallet(), MemoryKeychain::new());
    drop(create_wallet(&wdir, CreateAuth::Keychain, &mut kc, T0).unwrap());
    file_with_mode(&wdir.join(KEYRING_TEMP_FILE), 0o400);
    file_with_mode(&wdir.join("erase.tmp"), 0o200);
    state_leftover(&wdir, "state-00000000000000FE", [0o300, 0o200, 0o400]);
    erase_wallet(&wdir, &mut kc).unwrap();
    assert!(names(&wdir).is_empty());
}

/// Another process can move the made folder aside before the lock and put an owned empty folder
/// in its place. A failure after the lock then keeps the replacement and its mode.
#[test]
fn create_keeps_a_folder_that_took_the_place_of_the_made_folder() {
    let dir = TestDir::new("modes-replaced");
    let path = dir.wallet();
    private_dir(&path);
    let made = fs::symlink_metadata(&path)
        .map(|m| (m.dev(), m.ino()))
        .unwrap();
    fs::rename(&path, dir.0.join("moved-aside")).unwrap();
    fs::create_dir(&path).unwrap();
    set_mode(&path, 0o755);
    plan::arm_watching(None, None);
    drop(HardenedRoot::lock_empty(&path, None));
    let capture = plan::disarm_calls().iter().position(|c| c.op == "fstat");
    set_mode(&path, 0o755);
    plan::arm(Some((capture.unwrap(), Mode::FailOnce)));
    let locked = HardenedRoot::lock_empty(&path, Some(made));
    plan::disarm();
    assert!(locked.is_err());
    assert_eq!(mode(&path), 0o755);
}
