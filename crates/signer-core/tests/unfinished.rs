//! A state directory whose setup was cut short before its header was written (the power went
//! during setup) holds nothing yet: it reads as damaged, and can be erased to start again.

use signer_core::storage::{self, OpenError, StateDir};

fn unfinished(parent: &tempfile::TempDir) -> std::path::PathBuf {
    let path = parent.path().join("signer");
    std::fs::create_dir(&path).unwrap();
    std::fs::write(path.join("header.tmp"), b"OFSD").unwrap();
    path
}

#[test]
fn a_state_dir_without_a_header_is_corrupt() {
    let parent = tempfile::tempdir().unwrap();
    let path = unfinished(&parent);
    match StateDir::open(&path, "pw") {
        Err(OpenError::Corrupt { file }) => assert_eq!(file, "header"),
        Err(other) => panic!("expected Corrupt, got {other}"),
        Ok(_) => panic!("opened"),
    }
}

#[test]
fn a_state_dir_without_a_header_can_be_erased() {
    let parent = tempfile::tempdir().unwrap();
    let path = unfinished(&parent);
    storage::erase_dir(&path).unwrap();
    assert!(!path.exists());
    StateDir::create(&path, "pw").unwrap();
}

/// The lock is the directory's own: a live signer keeps it even if its header is taken away,
/// so the directory can't be erased under the live signer.
#[test]
fn a_live_signer_keeps_its_lock_without_its_header() {
    let parent = tempfile::tempdir().unwrap();
    let path = parent.path().join("signer");
    let state = StateDir::create(&path, "pw").unwrap();
    std::fs::remove_file(path.join("header")).unwrap();

    assert!(storage::erase_dir(&path).is_err());
    assert!(matches!(StateDir::open(&path, "pw"), Err(OpenError::InUse)));
    drop(state);
    storage::erase_dir(&path).unwrap();
}
