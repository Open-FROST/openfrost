//! `DirRoot` tests for `enclave-pending` durability, permissions, cap and symlink hardening.

use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use super::DirRoot;
use crate::pending::MAX_PENDING_LEN;
use crate::platform::Root;

static PENDING_COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn fresh() -> Self {
        let id = PENDING_COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "ofw-keyslot-pending-root-{}-{id}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).expect("create temp test dir");
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn pending_round_trip_and_delete_when_absent() {
    let temp = TempDir::fresh();
    let mut root = DirRoot::open(temp.0.clone()).expect("open root");
    assert_eq!(root.read_pending(), Ok(None));
    assert_eq!(root.delete_pending(), Ok(()));

    root.write_pending(b"pending-v1").expect("write pending");
    assert!(!temp.0.join("enclave-pending.tmp").exists());
    assert_eq!(root.read_pending(), Ok(Some(b"pending-v1".to_vec())));

    root.write_pending(b"pending-v2")
        .expect("overwrite pending");
    assert_eq!(root.read_pending(), Ok(Some(b"pending-v2".to_vec())));

    fs::write(temp.0.join("enclave-pending.tmp"), b"leftover").expect("plant tmp");
    root.delete_pending().expect("delete pending");
    assert!(!temp.0.join("enclave-pending").exists());
    assert!(!temp.0.join("enclave-pending.tmp").exists());
    assert_eq!(root.read_pending(), Ok(None));
}

#[test]
fn read_pending_caps_size_at_max_plus_one() {
    let temp = TempDir::fresh();
    let mut root = DirRoot::open(temp.0.clone()).expect("open root");
    let oversize = vec![0x5a; MAX_PENDING_LEN + 1024];
    fs::write(temp.0.join("enclave-pending"), &oversize).expect("write oversize");

    let read = root.read_pending().expect("capped read").expect("present");
    assert_eq!(read.len(), MAX_PENDING_LEN + 1);
}

#[cfg(unix)]
#[test]
fn pending_write_sets_0600_and_replaces_symlink_tmp() {
    use std::os::unix::fs::{symlink, PermissionsExt};

    let temp = TempDir::fresh();
    let mut root = DirRoot::open(temp.0.clone()).expect("open root");
    let victim = temp.0.join("victim");
    fs::write(&victim, b"untouched").expect("write victim");
    symlink(&victim, temp.0.join("enclave-pending.tmp")).expect("symlink tmp");

    root.write_pending(b"record-bytes")
        .expect("write over symlink tmp");
    assert_eq!(fs::read(&victim).expect("victim intact"), b"untouched");
    let meta = fs::symlink_metadata(temp.0.join("enclave-pending")).expect("meta");
    assert!(meta.file_type().is_file());
    assert_eq!(meta.permissions().mode() & 0o777, 0o600);
}

#[cfg(unix)]
#[test]
fn pending_read_refuses_symlink_and_fifo() {
    use std::os::unix::fs::symlink;
    use std::process::Command;

    let temp = TempDir::fresh();
    let mut root = DirRoot::open(temp.0.clone()).expect("open root");
    let victim = temp.0.join("victim");
    fs::write(&victim, b"untouched").expect("write victim");
    symlink(&victim, temp.0.join("enclave-pending")).expect("symlink pending");
    assert_eq!(
        root.read_pending().unwrap_err().kind(),
        ErrorKind::InvalidInput
    );
    root.delete_pending().expect("delete symlink pending");
    assert_eq!(fs::read(&victim).expect("victim intact"), b"untouched");

    let status = Command::new("mkfifo")
        .arg(temp.0.join("enclave-pending"))
        .status()
        .expect("mkfifo");
    assert!(status.success());
    assert_eq!(
        root.read_pending().unwrap_err().kind(),
        ErrorKind::InvalidInput
    );
}
