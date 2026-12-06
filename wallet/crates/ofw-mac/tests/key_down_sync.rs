//! These tests verify that a `keyDown:` syncs focus and cancels a stale composition before it pins
//! its origin, and that a press pinned on a secure field ends at once.

mod common;

use common::probe::Probe;
use ofw_mac::text_input::{
    drive_begin_key_down, drive_finish_key_down, drive_insert_text, drive_set_marked_text,
    ImeState, Utf16Range,
};
use ofw_ui::{App, Column, Event, Key, Mods, Role, Theme};

fn press(ch: char) -> Event {
    Event::Key {
        key: Key::Char(ch),
        mods: Mods::NONE,
        down: true,
    }
}

fn cancel() -> Event {
    Event::ImePreedit {
        text: String::new(),
        caret: 0,
    }
}

#[test]
fn begin_key_down_cancels_stale_composition_before_pinning_new_focus() {
    let (a_widget, a) = Probe::new(Role::TextField, "");
    let (b_widget, b) = Probe::new(Role::TextField, "");
    let mut app = App::new(
        Box::new(Column::new().push(a_widget).push(b_widget)),
        Theme::light(),
    );
    assert!(app.set_focus(Some(a.id)).0);
    let mut ime = ImeState::new();
    let (caret, none) = (Utf16Range::new(2, 0), Utf16Range::NOT_FOUND);
    drive_set_marked_text(&mut app, &mut ime, "ni".into(), caret, none);
    assert_eq!(*a.preedit.borrow(), "ni");
    assert!(app.set_focus(Some(b.id)).0);

    drive_begin_key_down(&mut app, &mut ime);
    drive_insert_text(&mut app, &mut ime, "x".into(), Utf16Range::NOT_FOUND);
    drive_finish_key_down(&mut app, &mut ime, Some(press('x')));

    assert_eq!(a.events.borrow().last(), Some(&cancel()));
    assert!(a.preedit.borrow().is_empty());
    assert_eq!(
        *b.events.borrow(),
        vec![press('x'), Event::Text("x".into())]
    );
}

#[test]
fn press_pinned_on_a_secure_field_stays_aborted_after_the_field_turns_plain() {
    let (s_widget, s) = Probe::new(Role::SecureTextField, "");
    let mut app = App::new(Box::new(Column::new().push(s_widget)), Theme::light());
    assert!(app.set_focus(Some(s.id)).0);
    let mut ime = ImeState::new();

    drive_begin_key_down(&mut app, &mut ime);
    *s.role.borrow_mut() = Role::TextField;
    let _ = app.update_root(|_, _| ());
    drive_insert_text(&mut app, &mut ime, "x".into(), Utf16Range::NOT_FOUND);
    drive_finish_key_down(&mut app, &mut ime, Some(press('x')));
    assert!(s.events.borrow().is_empty());
}
