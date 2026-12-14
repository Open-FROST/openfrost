//! Unit tests for Unix filesystem hardening, exclusive locks, atomic writes and xattrs.

#![forbid(unsafe_code)]

use std::fs;
use std::io::{self, ErrorKind};
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use ofw_keyslot::Root;

use crate::fs_atomic::{write_atomic, write_atomic_with_syncs, AtomicWriteError};
use crate::fs_unix::{is_close_on_exec, open_dir_at, open_file_write_at};
use crate::root::HardenedRoot;
use crate::StorageError;

static NEXT_ID: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("ofw-storage-{label}-{}-{id}", std::process::id()));
        fs::create_dir_all(&path).expect("create temp test dir");
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn create_dir_0700_and_atomic_write_0600_modes() {
    let tmp = TempDir::new("modes");
    let wallet_dir = tmp.path().join("wallet");
    let mut root = HardenedRoot::create_or_open(wallet_dir.clone()).expect("create root");
    let dir_mode = fs::symlink_metadata(&wallet_dir)
        .unwrap()
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(dir_mode, 0o700);
    assert!(root.dev_ino().1 != 0);

    root.write_temp(b"keyring-data").expect("write temp");
    root.replace_keyring().expect("replace keyring");
    root.sync_root().expect("sync root");
    root.sync_keyring().expect("sync keyring");
    let file_mode = fs::symlink_metadata(wallet_dir.join("keyring"))
        .unwrap()
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(file_mode, 0o600);
    assert_eq!(
        root.read_keyring().unwrap().as_deref(),
        Some(&b"keyring-data"[..])
    );
}

#[test]
fn exclusive_flock_rejects_second_opener_and_releases_on_drop() {
    let tmp = TempDir::new("flock");
    let dir = tmp.path().join("wallet");
    let first = HardenedRoot::create_or_open(dir.clone()).expect("first open");
    assert_eq!(
        HardenedRoot::open_existing(dir.clone()).unwrap_err(),
        StorageError::InUse
    );
    drop(first);
    let _second = HardenedRoot::open_existing(dir).expect("reopen after drop");
}

#[test]
fn rejects_symlink_and_hard_link_on_read_and_replace() {
    let tmp = TempDir::new("links");
    let dir = tmp.path().join("wallet");
    let mut root = HardenedRoot::create_or_open(dir.clone()).expect("create root");
    let real = tmp.path().join("outside");
    fs::write(&real, b"outside").unwrap();
    let kr = dir.join("keyring");

    symlink(&real, &kr).unwrap();
    assert_eq!(
        root.read_keyring().unwrap_err().kind(),
        ErrorKind::InvalidInput
    );
    fs::remove_file(&kr).unwrap();

    fs::hard_link(&real, &kr).unwrap();
    assert_eq!(
        root.read_keyring().unwrap_err().kind(),
        ErrorKind::InvalidInput
    );
    root.write_temp(b"new").unwrap();
    assert_eq!(
        root.replace_keyring().unwrap_err().kind(),
        ErrorKind::InvalidInput
    );
}

#[test]
fn rejects_fifo_and_symlink_root_without_blocking() {
    let tmp = TempDir::new("fifo");
    let dir = tmp.path().join("wallet");
    let mut root = HardenedRoot::create_or_open(dir.clone()).expect("create root");
    let kr = dir.join("keyring");
    assert!(Command::new("mkfifo")
        .arg(&kr)
        .status()
        .expect("mkfifo")
        .success());
    assert_eq!(
        root.read_keyring().unwrap_err().kind(),
        ErrorKind::InvalidInput
    );
    assert_eq!(
        root.sync_keyring().unwrap_err().kind(),
        ErrorKind::InvalidInput
    );

    let link_root = tmp.path().join("link-wallet");
    symlink(&dir, &link_root).unwrap();
    assert!(matches!(
        HardenedRoot::open_existing(link_root),
        Err(StorageError::Io(_, ErrorKind::InvalidInput))
    ));
}

#[test]
fn write_atomic_splits_pre_rename_and_post_rename_sync_faults() {
    let tmp = TempDir::new("atomic");
    let dir = tmp.path().join("wallet");
    let root = HardenedRoot::create_or_open(dir.clone()).expect("create root");
    let (fd, target, temp) = (root.dir_fd(), dir.join("state"), dir.join("state.tmp"));
    write_atomic(&fd, &target, &temp, b"v1").expect("initial write");

    let fail_pre = |_: &fs::File| Err(io::Error::from(ErrorKind::WriteZero));
    let pre = write_atomic_with_syncs(&fd, &target, &temp, b"v2", fail_pre, |_| Ok(()));
    assert_eq!(pre, Err(AtomicWriteError::PreRename(ErrorKind::WriteZero)));
    assert_eq!(fs::read(&target).unwrap(), b"v1");
    assert!(fs::symlink_metadata(&temp).is_err());

    let fail_post = |_: &fs::File| Err(io::Error::from(ErrorKind::Interrupted));
    let post = write_atomic_with_syncs(&fd, &target, &temp, b"v3", |_| Ok(()), fail_post);
    assert_eq!(
        post,
        Err(AtomicWriteError::PostRename(ErrorKind::Interrupted))
    );
    assert_eq!(fs::read(&target).unwrap(), b"v3");
}

#[test]
fn erase_state_wipes_state_files_and_spares_hard_link_targets() {
    let tmp = TempDir::new("erase");
    let dir = tmp.path().join("wallet");
    let mut root = HardenedRoot::create_or_open(dir.clone()).expect("create root");
    let sub = dir.join("state-0000000000000001");
    fs::create_dir(&sub).unwrap();
    fs::set_permissions(&sub, fs::Permissions::from_mode(0o700)).unwrap();
    fs::write(sub.join("state"), b"secret-bytes").unwrap();
    fs::set_permissions(sub.join("state"), fs::Permissions::from_mode(0o600)).unwrap();
    let outside = tmp.path().join("kept");
    fs::write(&outside, b"shared-content").unwrap();
    fs::hard_link(&outside, sub.join("state.tmp")).unwrap();

    root.erase_state("state-0000000000000001")
        .expect("erase succeeds");
    assert!(!sub.exists());
    assert_eq!(fs::read(&outside).unwrap(), b"shared-content");
    root.erase_state("state-0000000000000001")
        .expect("absent state directory counts as erased");
}

#[test]
fn descriptor_relative_opens_close_on_exec() {
    let tmp = TempDir::new("cloexec");
    let dir = tmp.path().join("wallet");
    let root = HardenedRoot::create_or_open(dir.clone()).expect("create root");
    let sub = dir.join("state-0000000000000001");
    fs::create_dir(&sub).unwrap();
    fs::set_permissions(&sub, fs::Permissions::from_mode(0o700)).unwrap();
    fs::write(sub.join("state"), b"sealed").unwrap();
    fs::set_permissions(sub.join("state"), fs::Permissions::from_mode(0o600)).unwrap();

    let state_dir = open_dir_at(&root.dir_fd(), "state-0000000000000001").unwrap();
    assert!(is_close_on_exec(&state_dir).unwrap());
    let (file, _) = open_file_write_at(&state_dir, "state").unwrap().unwrap();
    assert!(is_close_on_exec(&file).unwrap());
}

#[cfg(target_os = "macos")]
#[test]
fn macos_sets_time_machine_exclusion_xattr_on_wallet_dir() {
    let tmp = TempDir::new("tm");
    let dir = tmp.path().join("wallet");
    let root = HardenedRoot::create_or_open(dir).expect("create root");
    assert_eq!(root.backup_warning(), None);
    let val = crate::fs_unix::read_time_machine_xattr(&root.dir_fd()).expect("read xattr");
    assert!(val.starts_with(b"bplist00"));
    assert!(val
        .windows(b"com.apple.backupd".len())
        .any(|w| w == b"com.apple.backupd"));
}
