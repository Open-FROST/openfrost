//! Tests for folders and entries without an owner bit. A user's change leaves such a folder, and a
//! narrowing umask with a crash leaves such an empty entry. The tests also cover a folder that
//! takes the place of the folder that create made.

#![forbid(unsafe_code)]

use std::fs;
use std::io::ErrorKind;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::Path;

use crate::fault::plan::{self, Mode};
use crate::fs_unix::current_uid;
use crate::keychain::MemoryKeychain;
use crate::layout::{ERASE_FILE, ERASE_TEMP_FILE, KEYRING_TEMP_FILE};
use crate::root::HardenedRoot;
use crate::tests_create::private_dir;
use crate::tests_lifecycle::{TestDir, T0};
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

/// Writes `bytes` to a file and then gives the file `mode`.
fn file_with_mode(path: &Path, bytes: &[u8], mode: u32) {
    fs::write(path, bytes).unwrap();
    set_mode(path, mode);
}

/// Adds an empty state folder whose mode lacks an owner bit.
fn empty_state_leftover(dir: &Path, name: &str, mode: u32) {
    let state = private_dir(&dir.join(name));
    set_mode(&state, mode);
}

/// Lists a folder's entry names in order.
fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<_> = (fs::read_dir(dir).unwrap())
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// Storage never adds an owner bit, so create refuses a found folder that lacks an owner bit. The
/// refusal reads the folder's own mode before the open, so every such mode gets the same answer
/// on every system. The folder keeps its mode.
#[test]
fn create_refuses_a_found_folder_without_an_owner_bit() {
    let dir = TestDir::new("modes-found");
    let mut kc = MemoryKeychain::new();
    for found in [0o300, 0o100, 0o600, 0o400, 0o500, 0o644, 0o200, 0o000] {
        let wdir = dir.0.join(format!("found-{found:o}"));
        fs::create_dir(&wdir).unwrap();
        set_mode(&wdir, found);
        let created = create_wallet(&wdir, CreateAuth::Keychain, &mut kc, T0).map(drop);
        assert_eq!(created, Err(StorageError::PermissionsChanged), "{found:o}");
        assert_eq!(mode(&wdir), found);
    }
}

/// A narrowing umask and a crash leave entries without an owner bit, and only before any write.
/// Erase removes such empty entries without a wipe or a mode change.
#[test]
fn erase_removes_empty_entries_without_owner_bits() {
    let dir = TestDir::new("modes-erase");
    let (wdir, mut kc) = (dir.wallet(), MemoryKeychain::new());
    drop(create_wallet(&wdir, CreateAuth::Keychain, &mut kc, T0).unwrap());
    file_with_mode(&wdir.join(KEYRING_TEMP_FILE), b"", 0o400);
    file_with_mode(&wdir.join(ERASE_TEMP_FILE), b"", 0o000);
    empty_state_leftover(&wdir, "state-00000000000000FE", 0o300);
    empty_state_leftover(&wdir, "state-00000000000000FF", 0o600);
    erase_wallet(&wdir, &mut kc).unwrap();
    assert!(names(&wdir).is_empty());
}

/// Storage changes no owner bit, so erase can't wipe a written file without the owner's write bit.
/// Erase stops with its record, and the file keeps its bytes.
#[test]
fn erase_keeps_its_record_for_a_written_file_without_the_owner_write_bit() {
    let dir = TestDir::new("modes-erase-written");
    let (wdir, mut kc) = (dir.wallet(), MemoryKeychain::new());
    drop(create_wallet(&wdir, CreateAuth::Keychain, &mut kc, T0).unwrap());
    let stray = wdir.join(KEYRING_TEMP_FILE);
    file_with_mode(&stray, b"written", 0o400);
    let err = erase_wallet(&wdir, &mut kc).unwrap_err();
    assert_eq!(
        err,
        StorageError::Io("erase_wallet", ErrorKind::PermissionDenied)
    );
    assert!(wdir.join(ERASE_FILE).exists());
    assert_eq!(fs::read(&stray).unwrap(), b"written");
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
    let listing = plan::disarm_calls().iter().position(|c| c.op == "readdir");
    set_mode(&path, 0o755);
    plan::arm(Some((listing.unwrap(), Mode::FailOnce)));
    let locked = HardenedRoot::lock_empty(&path, Some(made));
    plan::disarm();
    assert!(locked.is_err());
    assert_eq!(mode(&path), 0o755);
}

/// Create syncs the parent of its folder, and the sync opens the parent for reading. A parent
/// without the owner's read bit stops create before any change. A made folder goes, and a found
/// folder keeps its mode.
#[test]
fn create_stops_in_a_parent_that_it_cannot_read() {
    if current_uid() == 0 {
        return;
    }
    let dir = TestDir::new("modes-unreadable-parent");
    let parent = private_dir(&dir.0.join("parent"));
    let (found, made) = (private_dir(&parent.join("found")), parent.join("made"));
    set_mode(&found, 0o750);
    set_mode(&parent, 0o300);
    let mut kc = MemoryKeychain::new();
    let in_found = create_wallet(&found, CreateAuth::Keychain, &mut kc, T0);
    let in_made = create_wallet(&made, CreateAuth::Keychain, &mut kc, T0);
    set_mode(&parent, 0o700);
    for err in [in_found.unwrap_err(), in_made.unwrap_err()] {
        assert_eq!(
            err,
            StorageError::Io("sync_parent", ErrorKind::PermissionDenied)
        );
    }
    assert_eq!((mode(&found), names(&found).len()), (0o750, 0));
    assert!(!made.exists());
}

#[test]
fn a_regular_file_at_a_generation_name_needs_a_wipe() {
    use std::io::Read;

    let dir = TestDir::new("generation-file");
    let wdir = private_dir(&dir.wallet());
    let record = wdir.join(ERASE_FILE);
    file_with_mode(&record, crate::layout::ERASE_RECORD, 0o600);
    let file = wdir.join("state-00000000000000aa");
    let secret = b"written";
    file_with_mode(&file, secret, 0o400);
    let mut kc = MemoryKeychain::new();
    assert_eq!(
        erase_wallet(&wdir, &mut kc),
        Err(StorageError::Io(
            "erase_wallet",
            ErrorKind::PermissionDenied
        ))
    );
    assert!(record.exists());
    assert_eq!(fs::read(&file).unwrap(), secret);
    set_mode(&file, 0o600);
    let mut held = fs::File::open(&file).unwrap();
    erase_wallet(&wdir, &mut kc).unwrap();
    assert!(names(&wdir).is_empty());
    let mut after = Vec::new();
    held.read_to_end(&mut after).unwrap();
    assert_eq!(after, vec![0; secret.len()]);
}
