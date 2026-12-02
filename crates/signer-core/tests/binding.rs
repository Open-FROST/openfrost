//! A state directory bound to a board opens only on that board: a copied SD card won't start
//! on another Raspberry Pi.

use signer_core::prf::device_keypair;
use signer_core::storage::{Binding, OpenError, StateDir};

const PASSWORD: &str = "correct horse";

fn board(serial: &str) -> Binding {
    Binding::new(serial.as_bytes().to_vec())
}

fn error(result: Result<StateDir, OpenError>) -> OpenError {
    match result {
        Err(e) => e,
        Ok(_) => panic!("the state directory opened"),
    }
}

#[test]
fn state_from_another_board_does_not_open() {
    let parent = tempfile::tempdir().unwrap();
    let path = parent.path().join("signer");
    let ours = board("00000000c0ffee01");
    let state = StateDir::create_bound(&path, PASSWORD, &ours).unwrap();
    let id = device_keypair(state.device_secret()).public_key();
    drop(state);

    let theirs = board("00000000c0ffee02");
    assert!(matches!(
        error(StateDir::open_bound(&path, PASSWORD, &theirs)),
        OpenError::OtherBoard
    ));
    assert!(matches!(
        error(StateDir::open(&path, PASSWORD)),
        OpenError::OtherBoard
    ));

    let reopened = StateDir::open_bound(&path, PASSWORD, &ours).unwrap();
    assert_eq!(device_keypair(reopened.device_secret()).public_key(), id);
}

/// The password is checked first, so a wrong one reads as wrong on any board.
#[test]
fn a_wrong_password_is_wrong_on_any_board() {
    let parent = tempfile::tempdir().unwrap();
    let path = parent.path().join("signer");
    drop(StateDir::create_bound(&path, PASSWORD, &board("01")).unwrap());

    for binding in [board("01"), board("02"), Binding::none()] {
        assert!(matches!(
            error(StateDir::open_bound(&path, "wrong horse", &binding)),
            OpenError::WrongPassword
        ));
    }
}

#[test]
fn an_unbound_state_dir_is_bound_to_no_board() {
    let parent = tempfile::tempdir().unwrap();
    let path = parent.path().join("signer");
    drop(StateDir::create(&path, PASSWORD).unwrap());

    assert!(matches!(
        error(StateDir::open_bound(&path, PASSWORD, &board("01"))),
        OpenError::OtherBoard
    ));
    StateDir::open_bound(&path, PASSWORD, &Binding::none()).unwrap();
}

/// The sealed files themselves are under the bound key: a header copied from a matching
/// directory can't open those files.
#[test]
fn the_sealed_files_need_the_board_too() {
    let parent = tempfile::tempdir().unwrap();
    let ours = parent.path().join("ours");
    let theirs = parent.path().join("theirs");
    drop(StateDir::create_bound(&ours, PASSWORD, &board("01")).unwrap());
    drop(StateDir::create_bound(&theirs, PASSWORD, &board("02")).unwrap());

    std::fs::copy(theirs.join("header"), ours.join("header")).unwrap();
    assert!(matches!(
        error(StateDir::open_bound(&ours, PASSWORD, &board("02"))),
        OpenError::Corrupt { .. }
    ));
}
