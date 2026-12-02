//! On macOS the state directory is kept out of Time Machine.
//!
//! In a file of its own, so in a process of its own: it runs other programs, and a program
//! starting up holds a copy of every open file for a moment, the state directory's lock among
//! them, which would make the state tests next to it see their directory in use.
#![cfg(target_os = "macos")]

use signer_laptop::state;

const PASSWORD: &str = "correct horse";

/// Temporary folders are already out of Time Machine, so `tmutil isexcluded` can't tell. This
/// reads the attribute itself and has `plutil` decode the attribute.
#[test]
fn keeps_the_state_out_of_time_machine() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("signer");
    let created = state::create(&path, PASSWORD).unwrap();
    assert_eq!(created.warning, None);

    let read = std::process::Command::new("xattr")
        .args(["-px", "com.apple.metadata:com_apple_backup_excludeItem"])
        .arg(&path)
        .output()
        .unwrap();
    assert!(read.status.success(), "no exclusion attribute");
    let hex = String::from_utf8(read.stdout).unwrap();
    let value: Vec<u8> = hex
        .split_whitespace()
        .map(|byte| u8::from_str_radix(byte, 16).unwrap())
        .collect();
    let attribute = dir.path().join("attribute.plist");
    std::fs::write(&attribute, value).unwrap();
    let decoded = std::process::Command::new("plutil")
        .arg("-p")
        .arg(&attribute)
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&decoded.stdout).trim(),
        r#""com.apple.backupd""#
    );
}
