//! These tests verify that panic recovery inside a `keyDown:` keeps the key press pinned and
//! aborted, so the rest of the press goes nowhere, while recovery outside a key press resets.
//! Recovery always ends the event batch in flight.

mod common;

use common::host::ProbeHost;
use common::probe::{Act, On, Probe, MENU_ITEM};
use ofw_mac::secure::catch_host_panic;
use ofw_mac::text_input::{
    drive_ime_batch, drive_ime_begin_key_down, drive_ime_finish_key_down, drive_ime_insert_text,
    drive_ime_set_marked_text, EventBatch, TextInputHost, Utf16Range,
};
use ofw_ui::{Event, Key, Mods, Role};

fn press(ch: char) -> Event {
    Event::Key {
        key: Key::Char(ch),
        mods: Mods::NONE,
        down: true,
    }
}

/// `callback` runs one `NSTextInputClient` callback the way its IMP does, inside a panic catcher.
fn callback(host: &mut ProbeHost, body: impl FnOnce(&mut ProbeHost)) {
    catch_host_panic((), host, body);
}

fn insert(host: &mut ProbeHost, text: &str, replacement: Utf16Range) {
    callback(host, |h| drive_ime_insert_text(h, text.into(), replacement));
}

fn finish(host: &mut ProbeHost, ch: char) {
    callback(host, |h| drive_ime_finish_key_down(h, Some(press(ch))));
}

#[test]
fn panic_after_focus_moved_to_plain_field_sends_nothing_there() {
    let (b_widget, b) = Probe::new(Role::TextField, "");
    let (a_widget, a) = Probe::new(Role::TextField, "e");
    a.on(On::Replace, Act::Focus(b.id));
    a.on(On::Cancel, Act::Panic);
    let mut host = ProbeHost::new(vec![a_widget, b_widget], a.id);

    drive_ime_begin_key_down(&mut host);
    callback(&mut host, |h| {
        let caret = Utf16Range::new(1, 0);
        drive_ime_set_marked_text(h, "é".into(), caret, Utf16Range::new(0, 1));
    });
    assert_eq!(host.focus(), Some(b.id));
    insert(&mut host, "x", Utf16Range::NOT_FOUND);
    finish(&mut host, 'e');
    assert!(b.events.borrow().is_empty());
}

#[test]
fn panic_with_focus_kept_drops_the_finish_and_spares_the_next_press() {
    let (a_widget, a) = Probe::new(Role::TextField, "e");
    a.on(On::Replace, Act::Panic);
    let mut host = ProbeHost::new(vec![a_widget], a.id);

    drive_ime_begin_key_down(&mut host);
    insert(&mut host, "é", Utf16Range::new(0, 1));
    finish(&mut host, 'e');
    assert_eq!(host.focus(), Some(a.id));
    assert!(!a
        .events
        .borrow()
        .iter()
        .any(|ev| matches!(ev, Event::Key { .. })));

    a.events.borrow_mut().clear();
    drive_ime_begin_key_down(&mut host);
    insert(&mut host, "z", Utf16Range::NOT_FOUND);
    finish(&mut host, 'z');
    assert_eq!(
        *a.events.borrow(),
        vec![press('z'), Event::Text("z".into())]
    );
}

#[test]
fn panic_outside_a_key_press_leaves_later_callbacks_unpinned() {
    let (a_widget, a) = Probe::new(Role::TextField, "e");
    a.on(On::Replace, Act::Panic);
    let mut host = ProbeHost::new(vec![a_widget], a.id);

    insert(&mut host, "é", Utf16Range::new(0, 1));
    insert(&mut host, "z", Utf16Range::NOT_FOUND);
    assert_eq!(a.events.borrow().last(), Some(&Event::Text("z".into())));
}

#[test]
fn panic_caught_inside_a_direct_batch_drops_its_text() {
    let (s_widget, s) = Probe::new(Role::SecureTextField, "");
    s.on(On::Menu, Act::Panic);
    let mut host = ProbeHost::new(vec![s_widget], s.id);
    let s_id = s.id;
    // A context menu item chosen inside the key's dispatch panics, and its catcher recovers.
    host.nested = Some(Box::new(move |h: &mut ProbeHost| {
        callback(h, |h| {
            let _ = h.deliver_to(s_id, Event::MenuCommand(MENU_ITEM));
        });
    }));

    let batch = EventBatch::new(Some(s_id), vec![press('s'), Event::Text("s".into())]);
    drive_ime_batch(&mut host, batch);
    assert_eq!(
        *s.events.borrow(),
        vec![press('s'), Event::MenuCommand(MENU_ITEM)]
    );
}
