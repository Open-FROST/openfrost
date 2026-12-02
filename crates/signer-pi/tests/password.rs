use signer_pi::entry::password::{PasswordEntry, PasswordOutcome, CHARSET, MAX_PASSWORD};
use signer_pi::input::Button;

/// Moves to `c` with the joystick and picks it with a press.
fn type_char(entry: &mut PasswordEntry, c: char) {
    let at = CHARSET.chars().position(|x| x == c).unwrap();
    while entry.cursor() != at {
        assert_eq!(entry.on(Button::Right), PasswordOutcome::Continue);
    }
    assert_eq!(entry.on(Button::Press), PasswordOutcome::Continue);
}

fn done(outcome: PasswordOutcome) -> String {
    match outcome {
        PasswordOutcome::Done(password) => password.to_string(),
        other => panic!("not done: {other:?}"),
    }
}

#[test]
fn the_charset_is_printable_ascii_without_space() {
    let mut chars: Vec<char> = CHARSET.chars().collect();
    chars.sort();
    let printable: Vec<char> = ('!'..='~').collect();
    assert_eq!(chars, printable);
}

#[test]
fn a_password_typed_with_the_joystick() {
    let mut entry = PasswordEntry::default();
    for c in "Ab1!".chars() {
        type_char(&mut entry, c);
    }
    assert_eq!(done(entry.on(Button::A)), "Ab1!");
}

#[test]
fn b_deletes_then_goes_back() {
    let mut entry = PasswordEntry::default();
    type_char(&mut entry, 'x');
    type_char(&mut entry, 'y');
    assert_eq!(entry.on(Button::B), PasswordOutcome::Continue);
    assert_eq!(entry.len(), 1);
    assert_eq!(entry.on(Button::B), PasswordOutcome::Continue);
    assert_eq!(entry.on(Button::B), PasswordOutcome::Back);
}

#[test]
fn an_empty_password_is_not_done() {
    let mut entry = PasswordEntry::default();
    assert_eq!(entry.on(Button::A), PasswordOutcome::Continue);
}

/// Only the last character typed is shown, so a glance at the screen reveals at most one character.
#[test]
fn shows_only_the_last_character() {
    let mut entry = PasswordEntry::default();
    assert_eq!(entry.masked(), "");
    for c in "abc".chars() {
        type_char(&mut entry, c);
    }
    assert_eq!(entry.masked(), "**c");
}

#[test]
fn stops_at_the_longest_password() {
    let mut entry = PasswordEntry::default();
    for _ in 0..MAX_PASSWORD + 3 {
        entry.on(Button::Press);
    }
    assert_eq!(entry.len(), MAX_PASSWORD);
}

#[test]
fn the_joystick_moves_by_rows_too() {
    let mut entry = PasswordEntry::default();
    entry.on(Button::Down);
    entry.on(Button::Right);
    entry.on(Button::Press);
    let columns = signer_pi::entry::password::COLUMNS;
    let expected = CHARSET.chars().nth(columns + 1).unwrap();
    assert_eq!(done(entry.on(Button::A)), expected.to_string());
}
