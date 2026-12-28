//! Regression tests for the redacted causes that an open reports when the state fails to load.

#![forbid(unsafe_code)]

use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use ofw_keyslot::MissingFloor;

use crate::fault::plan::{self, Mode};
use crate::keychain::MemoryKeychain;
use crate::layout::KEYRING_FILE;
use crate::tests_crash_targets::{ACTIVE, STATE};
use crate::tests_create::{private_dir, private_file};
use crate::tests_lifecycle::{TestDir, T0};
use crate::unlock::CreateAuth;
use crate::wallet_create::create_wallet;
use crate::wallet_dir::open_with_keychain;
use crate::{FormatError, StorageError};

/// Offset of the `OFWS` envelope's version byte, after the 4-byte magic.
const VERSION_BYTE: usize = 4;

#[test]
fn open_reports_why_the_state_did_not_load() {
    let dir = TestDir::new("state-errors");
    let (wdir, mut kc) = (dir.wallet(), MemoryKeychain::new());
    drop(create_wallet(&wdir, CreateAuth::Keychain, &mut kc, T0).unwrap());
    let state = wdir.join("state-0000000000000001/state");
    let mut open = || open_with_keychain(&wdir, &mut kc, MissingFloor::Refuse).err();

    let mut bytes = fs::read(&state).unwrap();
    bytes[VERSION_BYTE] ^= 0xFF;
    fs::write(&state, &bytes).unwrap();
    let unsupported = StorageError::Format(FormatError::UnsupportedVersion);
    assert_eq!(open(), Some(unsupported));

    fs::remove_file(&state).unwrap();
    assert_eq!(
        open(),
        Some(StorageError::Io("read_state", ErrorKind::NotFound))
    );
}

/// Checks that `adopt_state` syncs `state` and then its directory, and that failing either
/// barrier fails open with `Io("adopt_state", _)` and hands out no wallet.
fn assert_adopt_barriers(wdir: &Path, kc: &mut MemoryKeychain, expected: &[u8]) {
    plan::arm_watching(None, Some(wdir.to_path_buf()));
    let reopened = open_with_keychain(wdir, kc, MissingFloor::Refuse).unwrap();
    let trace = plan::disarm_calls();
    assert_eq!(reopened.snapshot(), Some(expected));
    drop(reopened);

    let read = trace.iter().rposition(|call| call.op == "read").unwrap();
    assert_eq!(trace[read + 1].op, "unlink");
    for (offset, target) in [(2, STATE), (3, ACTIVE)] {
        let sync = read + offset;
        assert_eq!(trace[sync].op, "sync");
        assert_eq!(trace[sync].synced.as_deref(), Some(Path::new(target)));
        plan::arm_watching(Some((sync, Mode::FailOnce)), Some(wdir.to_path_buf()));
        let err = open_with_keychain(wdir, kc, MissingFloor::Refuse).unwrap_err();
        let calls = plan::disarm_calls();
        assert_eq!(calls.len(), sync + 1);
        assert!(matches!(err, StorageError::Io("adopt_state", _)), "{err:?}");
    }
}

/// Reopening after a poisoned live write must sync the active state file and then its folder
/// before handing out the wallet, so both bytes and entry survive a power loss.
#[test]
fn reopening_after_a_poisoned_write_syncs_the_active_state_folder() {
    let dir = TestDir::new("state-adopt-sync");
    let (wdir, mut kc) = (dir.wallet(), MemoryKeychain::new());
    let mut w = create_wallet(&wdir, CreateAuth::Keychain, &mut kc, T0).unwrap();
    w.states.set_fail_next_post_sync(true);
    assert_eq!(
        w.save_snapshot(b"after", T0 + 1),
        Err(StorageError::Poisoned)
    );
    drop(w);
    assert_adopt_barriers(&wdir, &mut kc, b"after");
}

/// A restored wallet folder may hold its `state` file only in cache. Open must sync the file
/// itself before the state directory and hand out no wallet if either sync fails.
#[test]
fn opening_a_restored_wallet_syncs_its_state_file_before_the_directory() {
    let dir = TestDir::new("state-restore-sync");
    let (src, restored, mut kc) = (dir.wallet(), dir.0.join("restored"), MemoryKeychain::new());
    let mut w = create_wallet(&src, CreateAuth::Keychain, &mut kc, T0).unwrap();
    w.save_snapshot(b"restored", T0 + 1).unwrap();
    drop(w);

    private_dir(&restored);
    private_file(
        &restored.join(KEYRING_FILE),
        &fs::read(src.join(KEYRING_FILE)).unwrap(),
    );
    private_dir(&restored.join(ACTIVE));
    private_file(&restored.join(STATE), &fs::read(src.join(STATE)).unwrap());
    assert_adopt_barriers(&restored, &mut kc, b"restored");
}

/// The absence check must itself be fallible. A failed removal must stop adoption before sync.
#[test]
fn adoption_always_checks_the_temporary_entry_and_propagates_errors() {
    let dir = TestDir::new("adopt-unlink");
    let (path, mut kc) = (dir.wallet(), MemoryKeychain::new());
    drop(create_wallet(&path, CreateAuth::Keychain, &mut kc, T0).unwrap());
    let mut open = || open_with_keychain(&path, &mut kc, MissingFloor::Refuse);
    plan::arm(None);
    drop(open().unwrap());
    let calls = plan::disarm();
    let at = calls.iter().rposition(|op| *op == "read").unwrap() + 1;
    assert_eq!(calls[at], "unlink");
    let temp = path.join(crate::tests_crash_targets::TEMP);
    fs::write(&temp, b"not committed").unwrap();
    plan::arm(Some((at, Mode::FailOnce)));
    let error = open().unwrap_err();
    assert_eq!(plan::disarm().len(), at + 1);
    assert!(matches!(error, StorageError::Io("adopt_state", _)));
    assert_eq!(fs::read(&temp).unwrap(), b"not committed");
    drop(open().unwrap());
    assert!(!temp.exists());
}
