//! These tests verify that an event batch stops after any dispatch that moves focus away from its
//! origin, aborts the key press or discards a composition, even when focus comes back.

mod common;

use common::host::ProbeHost;
use common::probe::{Act, On, Probe};
use ofw_mac::secure::{plan_key_down, KeyDownPlan};
use ofw_mac::text_input::{
    drive_ime_batch, drive_ime_begin_key_down, drive_ime_discard, drive_ime_finish_key_down,
    drive_ime_set_marked_text, TextInputHost, Utf16Range,
};
use ofw_ui::{Event, Key, Mods, Role};

fn press(ch: char) -> Event {
    Event::Key {
        key: Key::Char(ch),
        mods: Mods::NONE,
        down: true,
    }
}

fn mark_e_acute(host: &mut ProbeHost) {
    let caret = Utf16Range::new(1, 0);
    drive_ime_set_marked_text(host, "é".into(), caret, Utf16Range::new(0, 1));
}

fn saw_preedit(events: &[Event]) -> bool {
    events
        .iter()
        .any(|ev| matches!(ev, Event::ImePreedit { text, .. } if !text.is_empty()))
}

#[test]
fn replace_moving_focus_away_and_cancel_taking_it_back_drops_trailing_preedit() {
    let (b_widget, b) = Probe::new(Role::TextField, "");
    let (a_widget, a) = Probe::new(Role::TextField, "e");
    a.on(On::Replace, Act::Focus(b.id));
    a.on(On::Cancel, Act::Focus(a.id));
    let mut host = ProbeHost::new(vec![a_widget, b_widget], a.id);

    drive_ime_begin_key_down(&mut host);
    mark_e_acute(&mut host);
    drive_ime_finish_key_down(&mut host, Some(press('e')));

    assert_eq!(host.focus(), Some(a.id));
    assert!(!host.ime.has_marked_text() && a.preedit.borrow().is_empty());
    assert!(!saw_preedit(&a.events.borrow()));
    assert!(b.events.borrow().is_empty());
}

#[test]
fn direct_batch_stops_when_its_key_moves_focus_away_and_back() {
    let (plain_widget, plain) = Probe::new(Role::TextField, "");
    let (sec_widget, sec) = Probe::new(Role::SecureTextField, "");
    sec.on(On::KeyDown, Act::Focus(plain.id));
    sec.on(On::KeyDown, Act::OpenMenu);
    sec.on(On::Menu, Act::Focus(sec.id));
    let mut host = ProbeHost::new(vec![sec_widget, plain_widget], sec.id);

    let plan = plan_key_down(&host.snapshot(), Some(press('s')), Some("s"));
    let KeyDownPlan::Direct(batch) = plan else {
        panic!("expected a direct plan on secure focus");
    };
    drive_ime_batch(&mut host, batch);

    assert_eq!(host.focus(), Some(sec.id));
    assert!(sec.text.borrow().is_empty());
    assert!(!sec
        .events
        .borrow()
        .iter()
        .any(|ev| matches!(ev, Event::Text(_))));
    assert!(plain.events.borrow().is_empty());
}

#[test]
fn composition_discarded_inside_a_dispatch_stops_the_batch() {
    let (a_widget, a) = Probe::new(Role::TextField, "e");
    let mut host = ProbeHost::new(vec![a_widget], a.id);
    // A window blur inside a nested run loop discards the composition.
    host.nested = Some(Box::new(|h: &mut ProbeHost| drive_ime_discard(h)));

    mark_e_acute(&mut host);

    assert_eq!(host.focus(), Some(a.id));
    assert!(!host.ime.has_marked_text() && a.preedit.borrow().is_empty());
    assert!(!saw_preedit(&a.events.borrow()));
}
