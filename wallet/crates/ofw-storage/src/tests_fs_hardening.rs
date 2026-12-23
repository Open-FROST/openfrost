//! Regression tests for path-component validation, mode enforcement, xattr isolation and erasure.

#![forbid(unsafe_code)]

use std::fs;
use std::io::ErrorKind;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use ofw_keyslot::Root;

use crate::fault::plan::{self, Mode};
use crate::root::HardenedRoot;
use crate::StorageError;

static NEXT_HID: AtomicU64 = AtomicU64::new(0);

struct WorkDir(PathBuf);

impl WorkDir {
    fn new(label: &str) -> Self {
        let id = NEXT_HID.fetch_add(1, Ordering::Relaxed);
        let p = std::env::temp_dir().join(format!("ofw-st-fh-{label}-{}-{id}", std::process::id()));
        fs::create_dir_all(&p).unwrap();
        Self(p)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for WorkDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn trailing_slash_and_dot_components_never_bypass_no_follow() {
    let tmp = WorkDir::new("slash");
    let real = tmp.path().join("real");
    let root = HardenedRoot::create_or_open(real.clone()).unwrap();
    drop(root);
    let link = tmp.path().join("link");
    symlink(&real, &link).unwrap();

    for bad in [
        format!("{}/", link.display()),
        format!("{}/.", link.display()),
        format!("{}/..", link.display()),
        format!("{}/", real.display()),
    ] {
        let err = HardenedRoot::open_existing(PathBuf::from(&bad)).unwrap_err();
        assert_eq!(err, StorageError::Io("open_dir", ErrorKind::InvalidInput));
    }
}

#[test]
fn permissive_modes_rejected_on_open_and_tightened_on_empty_create() {
    let tmp = WorkDir::new("perms");
    let wide = tmp.path().join("wide");
    fs::create_dir(&wide).unwrap();
    fs::set_permissions(&wide, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(
        HardenedRoot::open_existing(wide.clone()).unwrap_err(),
        StorageError::PermissionsChanged
    );

    let mut root = HardenedRoot::create_or_open(wide.clone()).unwrap();
    let mode = fs::symlink_metadata(&wide).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o700);

    let kr = wide.join("keyring");
    fs::write(&kr, b"too-wide").unwrap();
    fs::set_permissions(&kr, fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(
        root.read_keyring().unwrap_err().kind(),
        ErrorKind::PermissionDenied
    );
}

#[test]
fn create_or_open_refuses_non_empty_directory_without_touching_files() {
    let tmp = WorkDir::new("nonempty");
    let dir = tmp.path().join("docs");
    fs::create_dir(&dir).unwrap();
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
    let note = dir.join("important.txt");
    fs::write(&note, b"keep-me").unwrap();

    let err = HardenedRoot::create_or_open(dir).unwrap_err();
    assert_eq!(
        err,
        StorageError::Io("create_dir", ErrorKind::DirectoryNotEmpty)
    );
    assert_eq!(fs::read(&note).unwrap(), b"keep-me");
}

#[cfg(target_os = "macos")]
#[test]
fn open_existing_does_not_mutate_time_machine_xattr() {
    let tmp = WorkDir::new("noxattr");
    let dir = tmp.path().join("plain");
    fs::create_dir(&dir).unwrap();
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
    let root = HardenedRoot::open_existing(dir).unwrap();
    assert!(crate::fs_unix::read_time_machine_xattr(&root.dir_fd()).is_err());
}

#[test]
fn wallet_erase_leaves_unrelated_files() {
    let tmp = WorkDir::new("allowlist");
    let dir = tmp.path().join("wallet");
    let mut root = HardenedRoot::create_or_open(dir.clone()).unwrap();
    root.write_temp(b"kr-bytes").unwrap();
    root.replace_keyring().unwrap();
    let user_file = dir.join("user-note.txt");
    fs::write(&user_file, b"do-not-delete").unwrap();

    root.erase_wallet_entries_only().unwrap();
    let err = root.remove_locked_dir().unwrap_err();
    assert_eq!(
        err,
        StorageError::Io("erase_wallet", ErrorKind::DirectoryNotEmpty)
    );
    assert!(!dir.join("keyring").exists());
    assert_eq!(fs::read(&user_file).unwrap(), b"do-not-delete");
}

#[test]
fn a_state_erase_propagates_a_wipe_error_and_keeps_the_file() {
    let tmp = WorkDir::new("wipe-error");
    let other = tmp.path().join("other");
    let mut root = HardenedRoot::create_or_open(other.clone()).unwrap();
    let plant = || private_file(&private_dir(&other, STATE_DIR), "state");
    plant();
    plan::arm(None);
    root.erase_state(STATE_DIR).unwrap();
    let wipe = plan::disarm().iter().position(|op| *op == "wipe").unwrap();
    let state = plant();
    plan::arm(Some((wipe, Mode::FailOnce)));
    let err = root.erase_state(STATE_DIR).unwrap_err();
    plan::disarm();
    assert_eq!(
        err.kind(),
        std::io::Error::from_raw_os_error(libc::EIO).kind()
    );
    assert_eq!(fs::read(&state).unwrap(), b"keep-me");
}

const STATE_DIR: &str = "state-0000000000000001";

fn private_dir(parent: &Path, name: &str) -> PathBuf {
    let dir = parent.join(name);
    fs::create_dir(&dir).unwrap();
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
    dir
}

fn private_file(parent: &Path, name: &str) -> PathBuf {
    let file = parent.join(name);
    fs::write(&file, b"keep-me").unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
    file
}

#[test]
fn erase_state_and_delete_temp_never_recurse_into_unexpected_entries() {
    let tmp = WorkDir::new("norecurse");
    let dir = tmp.path().join("wallet");
    let mut root = HardenedRoot::create_or_open(dir.clone()).unwrap();
    let state_dir = private_dir(&dir, "state-0000000000000002");
    let state = private_file(&state_dir, "state");
    let victim = private_file(&private_dir(&state_dir, "nested"), "victim");
    assert!(root.erase_state("state-0000000000000002").is_err());
    assert!(!state.exists());
    assert_eq!(fs::read(&victim).unwrap(), b"keep-me");

    let temp_victim = private_file(&private_dir(&dir, "keyring.tmp"), "victim");
    assert!(root.delete_temp().is_err());
    assert_eq!(fs::read(&temp_victim).unwrap(), b"keep-me");
}

#[test]
fn wallet_states_rejects_symlink_state_dir_and_adopt_cleans_leftover_tmp() {
    let tmp = WorkDir::new("states");
    let wdir = tmp.path().join("wallet");
    let mut kc = crate::MemoryKeychain::new();
    let w =
        crate::create_wallet(&wdir, crate::CreateAuth::Keychain, &mut kc, 1_750_000_000).unwrap();
    drop(w);

    let sdir = wdir.join("state-0000000000000001");
    let stale_tmp = sdir.join("state.tmp");
    fs::write(&stale_tmp, b"partial").unwrap();
    let reopened =
        crate::open_with_keychain(&wdir, &mut kc, ofw_keyslot::MissingFloor::Refuse).unwrap();
    assert!(!stale_tmp.exists());
    drop(reopened);

    let outside = tmp.path().join("outside-state");
    fs::rename(&sdir, &outside).unwrap();
    symlink(&outside, &sdir).unwrap();
    assert!(matches!(
        crate::open_with_keychain(&wdir, &mut kc, ofw_keyslot::MissingFloor::Refuse),
        Err(StorageError::Io("read_state", _))
    ));
}

/// Places a hard link to a file that nobody may read, and a socket, where erase wipes files.
/// Returns the linked file outside the wallet. The socket sits at the live state's `state.tmp`,
/// which only the wipe removes. A fresh record's write unlinks `erase.tmp` before any wipe.
fn plant_unwipeable_entries(tmp: &WorkDir, wdir: &Path) -> PathBuf {
    let outside = tmp.path().join("outside");
    fs::write(&outside, b"another file's bytes").unwrap();
    fs::hard_link(&outside, wdir.join("keyring.tmp")).unwrap();
    fs::set_permissions(&outside, fs::Permissions::from_mode(0o000)).unwrap();
    let socket = tmp.path().join("s");
    drop(std::os::unix::net::UnixListener::bind(&socket).unwrap());
    let staged = wdir.join("state-0000000000000001").join("state.tmp");
    fs::rename(&socket, staged).unwrap();
    outside
}

#[test]
fn erase_unlinks_a_hard_link_or_a_socket_without_opening_the_entry() {
    let tmp = WorkDir::new("links");
    let wdir = tmp.path().join("wallet");
    let mut kc = crate::keychain::MemoryKeychain::new();
    let created = crate::create_wallet(&wdir, crate::CreateAuth::Keychain, &mut kc, 1);
    drop(created.unwrap());
    let outside = plant_unwipeable_entries(&tmp, &wdir);

    crate::erase_wallet(&wdir, &mut kc).expect("erase unlinks both entries");
    assert_eq!(fs::read_dir(&wdir).unwrap().count(), 0);
    fs::set_permissions(&outside, fs::Permissions::from_mode(0o600)).unwrap();
    assert_eq!(fs::read(&outside).unwrap(), b"another file's bytes");
}

#[test]
fn both_state_listings_bound_all_entries_before_filtering_or_wiping() {
    const LIMIT: usize = 4096;
    const GENERATION: &str = "state-0000000000000001";
    let dir = WorkDir::new("listing");
    let mut root = HardenedRoot::create_or_open(dir.path().join("wallet")).unwrap();
    let state = root.path().join(GENERATION);
    fs::create_dir(&state).unwrap();
    for n in 1..LIMIT {
        fs::File::create(root.path().join(n.to_string())).unwrap();
    }
    assert_eq!(root.states().unwrap(), [GENERATION]);
    let extra = root.path().join("extra");
    fs::File::create(&extra).unwrap();
    let read = root.states().map_err(|e| e.kind());
    let erase = root.erase_wallet_entries_only();
    assert_eq!(
        (read, erase),
        (
            Err(ErrorKind::InvalidData),
            Err(StorageError::Io("erase_wallet", ErrorKind::InvalidData))
        )
    );
    assert!(state.is_dir());
    fs::remove_file(extra).unwrap();
    root.erase_wallet_entries_only().unwrap();
    assert!(!state.exists());
}
