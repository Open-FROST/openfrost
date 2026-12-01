use signer_pi::input::{Button, Event, Keypad, Pressed, DEBOUNCE, REPEAT_DELAY, REPEAT_EVERY};
use std::time::Duration;

fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

/// Feeds `raw` to the keypad every 10 ms from `from` to `to`, and collects what it reports.
fn hold(keypad: &mut Keypad, raw: Pressed, from: u64, to: u64) -> Vec<(u64, Event)> {
    let mut events = vec![];
    for t in (from..=to).step_by(10) {
        events.extend(keypad.update(raw, ms(t)).into_iter().map(|e| (t, e)));
    }
    events
}

#[test]
fn a_press_counts_once_it_has_settled() {
    let mut keypad = Keypad::default();
    let a = Pressed::of(&[Button::A]);
    let down = hold(&mut keypad, a, 0, 100);
    assert_eq!(
        down,
        [(DEBOUNCE.as_millis() as u64, Event::Down(Button::A))]
    );
    assert!(keypad.held().contains(Button::A));

    let up = hold(&mut keypad, Pressed::NONE, 110, 200);
    assert_eq!(
        up,
        [(110 + DEBOUNCE.as_millis() as u64, Event::Up(Button::A))]
    );
    assert!(!keypad.held().contains(Button::A));
}

#[test]
fn a_bounce_is_not_a_press() {
    let mut keypad = Keypad::default();
    let a = Pressed::of(&[Button::A]);
    let mut events = vec![];
    for (t, raw) in [(0, a), (5, Pressed::NONE), (10, a), (15, Pressed::NONE)] {
        events.extend(keypad.update(raw, ms(t)));
    }
    assert_eq!(events, []);
    assert_eq!(hold(&mut keypad, Pressed::NONE, 20, 100), []);
}

#[test]
fn the_joystick_repeats_while_held_and_the_buttons_do_not() {
    let mut keypad = Keypad::default();
    let held = Pressed::of(&[Button::Down, Button::A]);
    let events = hold(&mut keypad, held, 0, 1000);
    let settle = DEBOUNCE.as_millis() as u64;
    let first_repeat = settle + REPEAT_DELAY.as_millis() as u64;
    let every = REPEAT_EVERY.as_millis() as u64;
    let downs: Vec<u64> = events
        .iter()
        .filter(|(_, e)| *e == Event::Down(Button::Down))
        .map(|(t, _)| *t)
        .collect();
    let expected: Vec<u64> = std::iter::once(settle)
        .chain((first_repeat..=1000).step_by(every as usize))
        .collect();
    assert_eq!(downs, expected);
    let a_downs = events.iter().filter(|(_, e)| *e == Event::Down(Button::A));
    assert_eq!(a_downs.count(), 1);
}

#[test]
fn buttons_are_told_apart() {
    let mut keypad = Keypad::default();
    let events = hold(&mut keypad, Pressed::of(&[Button::B, Button::Left]), 0, 30);
    let mut buttons: Vec<Event> = events.into_iter().map(|(_, e)| e).collect();
    buttons.sort_by_key(|e| format!("{e:?}"));
    assert_eq!(buttons, [Event::Down(Button::B), Event::Down(Button::Left)]);
}
