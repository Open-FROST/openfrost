//! Unrecorded wallet fragments can be the only surviving copy of a generation.

#![forbid(unsafe_code)]

use std::fs;
use std::path::Path;

use ofw_keyslot::MissingFloor;

use crate::fault::plan;
use crate::layout::{ERASE_FILE, ERASE_RECORD, ERASE_TEMP_FILE, KEYRING_FILE, KEYRING_TEMP_FILE};
use crate::tests_create::{private_dir, private_file};
use crate::tests_lifecycle::{pw, TestDir, T0};
use crate::{
    create_wallet, open_with_keychain, open_with_password, probe_wallet, CreateAuth,
    MemoryKeychain, StorageError, WalletProbe,
};

const ACTIVE: &str = "state-0000000000000001";
const OTHER: &str = "state-00000000000000AB";

fn failed_opens(dir: &Path, kc: &mut MemoryKeychain) -> [StorageError; 2] {
    let missing = MissingFloor::Accept;
    let pass = pw("unverified-password");
    [
        open_with_password(dir, &pass, kc, missing).unwrap_err(),
        open_with_keychain(dir, kc, missing).unwrap_err(),
    ]
}

#[test]
fn a_later_keyring_restore_recovers_the_original_snapshot() {
    let tmp = TestDir::new("later-keyring");
    let (dir, mut kc) = (tmp.wallet(), MemoryKeychain::new());
    let mut w = create_wallet(&dir, CreateAuth::Keychain, &mut kc, T0).unwrap();
    w.save_snapshot(b"surviving data", T0 + 1).unwrap();
    drop(w);
    let backup = tmp.0.join("saved");
    fs::rename(dir.join(KEYRING_FILE), &backup).unwrap();
    let state = dir.join(ACTIVE).join("state");
    let before = fs::read(&state).unwrap();
    failed_opens(&dir, &mut kc);
    assert_eq!(fs::read(state).expect("state survived"), before);
    fs::rename(backup, dir.join(KEYRING_FILE)).unwrap();
    let w = open_with_keychain(&dir, &mut kc, MissingFloor::Refuse).unwrap();
    assert_eq!(w.snapshot(), Some(&b"surviving data"[..]));
}

fn assert_read_only(dir: &Path, expected: WalletProbe, error: StorageError) {
    let mut kc = MemoryKeychain::new();
    plan::arm(None);
    let probe = probe_wallet(dir, &kc);
    let errors = failed_opens(dir, &mut kc);
    let calls = plan::disarm();
    for op in &calls {
        assert!(
            matches!(*op, "flock" | "read" | "readdir.states" | "fstatat"),
            "{calls:?}"
        );
    }
    assert_eq!(probe, Ok(expected));
    assert_eq!(errors, [error; 2]);
}

#[test]
fn unrecorded_fragments_survive_both_unlock_paths() {
    for state in [false, true] {
        for temp in [false, true] {
            for key_temp in [false, true] {
                check_fragments(state, temp, key_temp);
            }
        }
    }
}

fn assert_recovery(dir: &Path) {
    assert_read_only(dir, WalletProbe::NeedsRecovery, StorageError::NeedsRecovery);
}

fn check_fragments(state: bool, temp: bool, key_temp: bool) {
    let tmp = TestDir::new("restore");
    let dir = private_dir(&tmp.wallet());
    private_file(&dir.join(ERASE_TEMP_FILE), b"partial");
    assert_read_only(&dir, WalletProbe::Empty, StorageError::NotFound);
    if key_temp {
        private_file(&dir.join(KEYRING_TEMP_FILE), b"backup");
        assert_recovery(&dir);
    }
    let generation = private_dir(&dir.join(ACTIVE));
    if state {
        private_file(&generation.join("state"), b"sealed");
    }
    if temp {
        private_file(&generation.join("state.tmp"), b"uncommitted");
    }
    assert_recovery(&dir);
    private_dir(&dir.join(OTHER));
    assert_recovery(&dir);
    private_file(&dir.join(ERASE_FILE), ERASE_RECORD);
    assert_read_only(&dir, WalletProbe::ErasePending, StorageError::ErasePending);
}

#[test]
fn an_incomplete_restore_with_a_valid_keyring_keeps_other_generations() {
    let tmp = TestDir::new("other-generation");
    let (dir, mut kc) = (tmp.wallet(), MemoryKeychain::new());
    drop(create_wallet(&dir, CreateAuth::Keychain, &mut kc, T0).unwrap());
    fs::rename(dir.join(ACTIVE), dir.join(OTHER)).unwrap();
    let other = dir.join(OTHER).join("state");
    let before = fs::read(&other).unwrap();
    private_file(&dir.join(KEYRING_TEMP_FILE), b"later version");
    failed_opens(&dir, &mut kc);
    assert_eq!(fs::read(other).expect("generation survived"), before);
    assert!(dir.join(KEYRING_TEMP_FILE).exists());
}

#[test]
fn an_invalid_keyring_cannot_authorize_cleanup() {
    let tmp = TestDir::new("invalid-keyring");
    let dir = private_dir(&tmp.wallet());
    private_file(&dir.join(KEYRING_FILE), b"unreadable");
    private_file(&dir.join(KEYRING_TEMP_FILE), b"possible backup");
    failed_opens(&dir, &mut MemoryKeychain::new());
    assert!(dir.join(KEYRING_TEMP_FILE).exists());
}

#[test]
fn invalid_credentials_leave_a_complete_wallet_and_temporary_keyring_alone() {
    let tmp = TestDir::new("wrong-credential");
    let (dir, mut kc) = (tmp.wallet(), MemoryKeychain::new());
    drop(create_wallet(&dir, CreateAuth::Keychain, &mut kc, T0).unwrap());
    private_file(&dir.join(KEYRING_TEMP_FILE), b"prior bytes");
    plan::arm(None);
    failed_opens(&dir, &mut MemoryKeychain::new());
    let calls = plan::disarm();
    assert!(
        calls.iter().all(|op| matches!(*op, "flock" | "read")),
        "{calls:?}"
    );
    assert!(dir.join(KEYRING_TEMP_FILE).exists());
}

#[test]
fn temp_probe_uses_the_locked_directory_and_does_not_follow_links() {
    let tmp = TestDir::new("temp-link");
    let dir = private_dir(&tmp.wallet());
    let link = dir.join(KEYRING_TEMP_FILE);
    std::os::unix::fs::symlink("missing", &link).unwrap();
    let kc = MemoryKeychain::new();
    plan::arm(None);
    let probe = probe_wallet(&dir, &kc);
    let calls = plan::disarm();
    assert_eq!(probe, Ok(WalletProbe::NeedsRecovery));
    assert_eq!(calls.last(), Some(&"fstatat"));
    plan::arm(Some((calls.len() - 1, plan::Mode::FailOnce)));
    let failed = probe_wallet(&dir, &kc);
    plan::disarm();
    let kind = std::io::Error::from_raw_os_error(libc::EIO).kind();
    assert_eq!(failed, Err(StorageError::Io("stat_keyring_temp", kind)));
    assert!(link.is_symlink());
}
