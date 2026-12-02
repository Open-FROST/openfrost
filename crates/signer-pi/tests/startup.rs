//! Starting the signer: a new one is set up with a device password, an existing one unlocked
//! with it, and a card that won't open can be erased.

mod common;

use common::{board, Board};
use signer_core::prf::device_keypair;
use signer_core::storage::{Binding, StateDir};
use signer_pi::input::Button::{self, Press, Right, A, B};
use signer_pi::startup;
use signer_pi::ui::ERASE_HOLD;
use std::path::Path;
use std::time::Duration;

/// The joystick moves that type "ab", then A to finish.
const AB: [Button; 4] = [Press, Right, Press, A];
/// "b" alone: a wrong password.
const JUST_B: [Button; 3] = [Right, Press, A];

fn ours() -> Binding {
    Binding::new(b"00000000c0ffee42".to_vec())
}

fn id(state: &StateDir) -> String {
    device_keypair(state.device_secret())
        .public_key()
        .to_string()
}

/// Makes a signer with device password "ab" through the screens, and returns its id.
fn set_up(b: &mut Board, path: &Path) -> String {
    b.hand.taps(&[A]); // past the note on device passwords
    b.hand.taps(&AB);
    b.hand.taps(&AB);
    let state = startup::unlock_or_create(&mut b.ui, path, &ours()).unwrap();
    id(&state)
}

#[test]
fn a_new_signer_is_set_up_then_unlocked() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("signer");
    let mut b = board();
    let made = set_up(&mut b, &path);

    b.hand.taps(&AB);
    let state = startup::unlock_or_create(&mut b.ui, &path, &ours()).unwrap();
    assert_eq!(id(&state), made);
}

#[test]
fn passwords_that_differ_are_asked_again() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("signer");
    let mut b = board();
    b.hand.taps(&[A]);
    b.hand.taps(&AB);
    b.hand.taps(&JUST_B);
    b.hand.taps(&[A]); // "didn't match"
    b.hand.taps(&AB);
    b.hand.taps(&AB);
    drop(startup::unlock_or_create(&mut b.ui, &path, &ours()).unwrap());
    StateDir::open_bound(&path, "ab", &ours()).unwrap();
}

#[test]
fn a_wrong_password_is_asked_again() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("signer");
    let mut b = board();
    let made = set_up(&mut b, &path);

    b.hand.taps(&JUST_B);
    b.hand.taps(&[A]); // "wrong password"
    b.hand.taps(&AB);
    let state = startup::unlock_or_create(&mut b.ui, &path, &ours()).unwrap();
    assert_eq!(id(&state), made);
}

/// A card from another board can be put back, or erased here for a new signer.
#[test]
fn a_card_from_another_board_can_be_erased_for_a_new_signer() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("signer");
    let theirs = Binding::new(b"00000000c0ffee43".to_vec());
    let old = id(&StateDir::create_bound(&path, "ab", &theirs).unwrap());

    let mut b = board();
    b.hand.taps(&AB);
    b.hand.then_hold(A, ERASE_HOLD + Duration::from_millis(300));
    b.hand.taps(&[A]);
    b.hand.taps(&AB);
    b.hand.taps(&AB);
    let state = startup::unlock_or_create(&mut b.ui, &path, &ours()).unwrap();
    assert_ne!(id(&state), old);
}

/// A forgotten password: B with nothing typed offers to erase, and B again returns to the
/// password screen.
#[test]
fn b_with_nothing_typed_offers_an_erase_and_b_goes_back() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("signer");
    let mut b = board();
    let made = set_up(&mut b, &path);

    b.hand.taps(&[B, B]);
    b.hand.taps(&AB);
    let state = startup::unlock_or_create(&mut b.ui, &path, &ours()).unwrap();
    assert_eq!(id(&state), made, "not erased");
}

/// Setup cut short by a power cut, before the header was written: the card is offered for
/// erasing, and the user sets up a new signer.
#[test]
fn a_setup_cut_short_can_be_erased_for_a_new_signer() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("signer");
    std::fs::create_dir(&path).unwrap();

    let mut b = board();
    b.hand.taps(&AB);
    b.hand.then_hold(A, ERASE_HOLD + Duration::from_millis(300));
    b.hand.taps(&[A]);
    b.hand.taps(&AB);
    b.hand.taps(&AB);
    drop(startup::unlock_or_create(&mut b.ui, &path, &ours()).unwrap());
    StateDir::open_bound(&path, "ab", &ours()).unwrap();
}
