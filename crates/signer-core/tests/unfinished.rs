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
