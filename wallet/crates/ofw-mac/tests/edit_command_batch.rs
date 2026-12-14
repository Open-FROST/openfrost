//! These tests verify that an Edit command press delivers its command only after an undisturbed
//! commit. The commit must leave focus, its secure state, the key press and the composition alone.
//! A commit that the press refuses delivers nothing.

mod common;

use common::host::ProbeHost;
use common::probe::Probe;
use ofw_mac::menu::CMD_PASTE;
use ofw_mac::secure_keys::{read_paste_guarded, PasteReadFailed};
use ofw_mac::text_input::{
    drive_ime_begin_key_down, drive_ime_finish_key_down, drive_ime_insert_text, drive_ime_key_down,
    drive_ime_menu_bar_command, drive_ime_set_marked_text, Utf16Range,
};
use ofw_ui::{Event, Key, Mods, Role};

const CLIP: &str = "clip";

fn mark(host: &mut ProbeHost, text: &str) {
    let caret = Utf16Range::new(text.len(), 0);
    drive_ime_set_marked_text(host, text.into(), caret, Utf16Range::NOT_FOUND);
}

/// `press_cmd_v` runs a `⌘V` `keyDown:` the way the Edit shortcut path does.
fn press_cmd_v(host: &mut ProbeHost) {
    drive_ime_key_down(host, |h| {
        drive_ime_menu_bar_command(h, CMD_PASTE, Some(CLIP.into()));
    });
}

fn pasted(events: &[Event]) -> bool {
    events.contains(&Event::Paste(CLIP.into()))
}

#[test]
fn commit_that_turns_the_field_secure_stops_the_paste() {
    let (a_widget, a) = Probe::new(Role::TextField, "");
    let mut host = ProbeHost::new(vec![a_widget], a.id);
    mark(&mut host, "ni");
    let role = a.role.clone();
    host.nested = Some(Box::new(move |h: &mut ProbeHost| {
        *role.borrow_mut() = Role::SecureTextField;
        let _ = h.app.update_root(|_, _| ());
    }));

    press_cmd_v(&mut host);
    assert_eq!(*a.text.borrow(), "ni");
    assert!(!pasted(&a.events.borrow()));
}

#[test]
fn commit_that_moves_focus_away_and_back_stops_the_paste() {
    let (a_widget, a) = Probe::new(Role::TextField, "");
    let (b_widget, b) = Probe::new(Role::TextField, "");
    let mut host = ProbeHost::new(vec![a_widget, b_widget], a.id);
    mark(&mut host, "ni");
    let (a_id, b_id) = (a.id, b.id);
    host.nested = Some(Box::new(move |h: &mut ProbeHost| {
        assert!(h.app.set_focus(Some(b_id)).0);
        assert!(h.app.set_focus(Some(a_id)).0);
    }));

    press_cmd_v(&mut host);
    assert_eq!(*a.text.borrow(), "ni");
    assert!(!pasted(&a.events.borrow()));
    assert!(b.events.borrow().is_empty());
}

#[test]
fn nested_press_that_starts_a_composition_stops_the_paste_and_keeps_its_marked_text() {
    let (a_widget, a) = Probe::new(Role::TextField, "");
    let mut host = ProbeHost::new(vec![a_widget], a.id);
    mark(&mut host, "ni");
    host.nested = Some(Box::new(|h: &mut ProbeHost| {
        drive_ime_key_down(h, |h| {
            drive_ime_begin_key_down(h);
            mark(h, "ha");
            drive_ime_finish_key_down(h, None);
        });
    }));

    press_cmd_v(&mut host);
    assert!(!pasted(&a.events.borrow()));
    assert_eq!(host.ime.marked_text(), Some("ha"));
    assert_eq!(*a.preedit.borrow(), "ha");
    assert_eq!(host.discards, 0);
}

#[test]
fn undisturbed_commit_discards_the_input_context_once_and_pastes() {
    let (a_widget, a) = Probe::new(Role::TextField, "");
    let mut host = ProbeHost::new(vec![a_widget], a.id);
    mark(&mut host, "ni");

    press_cmd_v(&mut host);
    assert_eq!(*a.text.borrow(), "ni");
    assert!(pasted(&a.events.borrow()));
    assert!(!host.ime.has_marked_text());
    assert_eq!(host.discards, 1);
}

/// `paste_with_no_pasteboard_text_still_commits_the_composition` reads the pasteboard the way
/// Edit → Paste does: a refused read ends the command, any other read reaches the driver.
#[test]
fn paste_with_no_pasteboard_text_still_commits_the_composition() {
    for pasteboard in [None, Some(String::new())] {
        let (a_widget, a) = Probe::new(Role::TextField, "");
        let mut host = ProbeHost::new(vec![a_widget], a.id);
        mark(&mut host, "ni");
        let read = read_paste_guarded(|| Some(()), || Ok(pasteboard.clone()));
        let clip = read.expect("an eligible paste with no text still runs");
        drive_ime_menu_bar_command(&mut host, CMD_PASTE, Some(clip));
        assert_eq!(*a.text.borrow(), "ni", "{pasteboard:?}");
        assert!(!host.ime.has_marked_text());
    }
}

/// `a_failed_pasteboard_read_keeps_the_composition` reads a pasteboard whose text cannot be read
/// the way Edit → Paste does: the refused read ends the command before it reaches the driver.
#[test]
fn a_failed_pasteboard_read_keeps_the_composition() {
    let (a_widget, a) = Probe::new(Role::TextField, "");
    let mut host = ProbeHost::new(vec![a_widget], a.id);
    mark(&mut host, "ni");
    if let Some(clip) = read_paste_guarded(|| Some(()), || Err(PasteReadFailed)) {
        drive_ime_menu_bar_command(&mut host, CMD_PASTE, Some(clip));
    }
    assert!(host.ime.has_marked_text(), "the composition stays");
    assert_eq!(*a.text.borrow(), "");
}

#[test]
fn paste_into_a_secure_field_still_arrives() {
    let (s_widget, s) = Probe::new(Role::SecureTextField, "");
    let mut host = ProbeHost::new(vec![s_widget], s.id);

    press_cmd_v(&mut host);
    assert!(pasted(&s.events.borrow()));
    assert_eq!(host.discards, 0);
}

#[test]
fn composition_that_focus_left_behind_ends_the_press_without_the_paste() {
    let (a_widget, a) = Probe::new(Role::TextField, "");
    let (b_widget, b) = Probe::new(Role::TextField, "");
    let mut host = ProbeHost::new(vec![a_widget, b_widget], a.id);
    mark(&mut host, "ni");
    assert!(host.app.set_focus(Some(b.id)).0);

    press_cmd_v(&mut host);
    assert_eq!(*a.preedit.borrow(), "");
    assert_eq!(*a.text.borrow(), "");
    assert!(!pasted(&b.events.borrow()));
    assert_eq!(host.discards, 1);
}

#[test]
fn paste_whose_commit_an_aborted_outer_press_refuses_delivers_nothing() {
    let (a_widget, a) = Probe::new(Role::TextField, "");
    let mut host = ProbeHost::new(vec![a_widget], a.id);
    // A nested press starts a composition, and a menu bar Paste runs before the outer press ends.
    host.nested = Some(Box::new(|h: &mut ProbeHost| {
        drive_ime_key_down(h, |h| {
            drive_ime_begin_key_down(h);
            mark(h, "ha");
            drive_ime_finish_key_down(h, None);
        });
        drive_ime_menu_bar_command(h, CMD_PASTE, Some(CLIP.into()));
    }));

    drive_ime_key_down(&mut host, |h| {
        drive_ime_begin_key_down(h);
        drive_ime_insert_text(h, "x".into(), Utf16Range::new(0, 0));
        let press = Event::Key {
            key: Key::Char('x'),
            mods: Mods::NONE,
            down: true,
        };
        drive_ime_finish_key_down(h, Some(press));
    });
    assert!(!pasted(&a.events.borrow()));
    assert_eq!(host.ime.marked_text(), Some("ha"));
    assert_eq!(*a.preedit.borrow(), "ha");
    assert_eq!(host.discards, 0);
}
