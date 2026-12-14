//! Checks the slot changes of an open wallet under umasks that clear an owner bit. The parent
//! makes a password wallet under its own umask, and a child copy of the test binary changes the
//! wallet's slots.

#![forbid(unsafe_code)]

use std::io::ErrorKind;

use ofw_keyslot::{ChangeCause, ChangeError, FloorError, IoError, MissingFloor};

use crate::keychain::MemoryKeychain;
use crate::tests_lifecycle::{pw, TestDir, T0};
use crate::tests_umask::{child_umask, is_child, run_child, wallet_of_parent, NARROWING_UMASKS};
use crate::unlock::{change_error, map_change_err, CreateAuth, Reauth};
use crate::wallet_create::create_wallet;
use crate::wallet_dir::open_with_password;
use crate::StorageError;

const FIRST: &str = "correct-horse-umask-first";
const NEXT: &str = "correct-horse-umask-next";
const TEST: &str = "tests_umask_slots::slot_changes_refuse_a_umask_that_clears_an_owner_bit";

/// An add makes a new `keyring.tmp`, and a replacement also makes a new state folder. Each change
/// refuses a umask that clears an owner bit of its new entry. The umask `0177` clears only the
/// owner's search bit, which no file uses, so the add succeeds under `0177`. A later failure with
/// another cause keeps its own error.
fn slot_changes_body() {
    let (first, next, mut kc) = (pw(FIRST), pw(NEXT), MemoryKeychain::new());
    let opened = open_with_password(&wallet_of_parent(), &first, &mut kc, MissingFloor::Accept);
    let mut wallet = opened.expect("open");
    let added =
        (wallet.add_password_slot(Reauth::Password(&first), &next, &next, &mut kc)).map(drop);
    match child_umask() & 0o600 {
        0 => assert_eq!(added, Ok(())),
        _ => assert_eq!(added, Err(StorageError::RestrictiveUmask)),
    }
    let slot = wallet.slot_ids().unwrap()[0];
    let reauth = Reauth::Password(&first);
    let replaced = wallet.replace_password_slot(reauth, slot, &next, &next, &mut kc, T0);
    assert_eq!(replaced.map(drop), Err(StorageError::RestrictiveUmask));
    let mismatch = wallet.add_password_slot(Reauth::Password(&first), &next, &first, &mut kc);
    let enrollment = ChangeError::NotCommitted(ChangeCause::EnrollmentFailed);
    assert_eq!(
        mismatch.map(drop),
        Err(StorageError::KeyslotChange(enrollment))
    );
}

#[test]
fn slot_changes_refuse_a_umask_that_clears_an_owner_bit() {
    if is_child() {
        return slot_changes_body();
    }
    let first = pw(FIRST);
    for umask in NARROWING_UMASKS {
        let dir = TestDir::new("umask-slots");
        let auth = CreateAuth::Password {
            typed: &first,
            retyped: &first,
        };
        drop(create_wallet(&dir.wallet(), auth, &mut MemoryKeychain::new(), T0).unwrap());
        run_child(umask, TEST, Some(&dir.wallet()));
    }
}

/// A umask refusal names the cause only of a change that never committed. An owner guard's
/// error is more serious, so the guard's error wins.
#[test]
fn an_owner_guard_error_wins_over_a_umask_refusal() {
    let unreadable = IoError::new("read_keyring", ErrorKind::Other);
    let guards = [
        ChangeError::BelowFloor,
        ChangeError::StaleStore,
        ChangeError::StoreExists,
        ChangeError::FloorUnreadable(FloorError::Io),
        ChangeError::KeyringUnreadable(unreadable),
    ];
    for err in guards {
        assert_eq!(change_error(err, true), map_change_err(err), "{err:?}");
    }
    let refused = ChangeError::NotCommitted(ChangeCause::Io(unreadable));
    assert_eq!(change_error(refused, true), StorageError::RestrictiveUmask);
}
