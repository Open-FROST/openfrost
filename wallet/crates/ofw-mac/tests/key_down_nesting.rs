//! These tests verify that a `keyDown:` nested inside another one gets its own pin, and that the
//! outer `keyDown:` ends aborted so its later callbacks, batches and finish deliver nothing. That
//! holds when the nested `keyDown:` unwinds to a catcher outside it, too.

mod common;

use common::host::ProbeHost;
use common::probe::{Act, On, Probe};
use ofw_mac::secure::catch_host_panic;
use ofw_mac::text_input::{
    drive_ime_begin_key_down, drive_ime_finish_key_down, drive_ime_insert_text, drive_ime_key_down,
    Utf16Range,
};
use ofw_ui::{Event, Key, Mods, Role};

fn press(ch: char) -> Event {
    Event::Key {
        key: Key::Char(ch),
        mods: Mods::NONE,
        down: true,
    }
}

/// `type_key` runs the callbacks of one plain key press inside `interpretKeyEvents:`.
fn type_key(h: &mut ProbeHost, ch: char) {
    drive_ime_begin_key_down(h);
    drive_ime_insert_text(h, ch.to_string(), Utf16Range::NOT_FOUND);
    drive_ime_finish_key_down(h, Some(press(ch)));
}

#[test]
fn nested_key_press_pins_its_own_focus_and_aborts_the_outer_one() {
    let (a_widget, a) = Probe::new(Role::TextField, "");
    let (b_widget, b) = Probe::new(Role::TextField, "");
    let mut host = ProbeHost::new(vec![a_widget, b_widget], a.id);
    let (a_id, b_id) = (a.id, b.id);
    // A nested run loop focuses B, delivers a whole key press there and gives focus back.
    host.nested = Some(Box::new(move |h: &mut ProbeHost| {
        assert!(h.app.set_focus(Some(b_id)).0);
        drive_ime_key_down(h, |h| type_key(h, 'z'));
        assert!(h.app.set_focus(Some(a_id)).0);
    }));

    drive_ime_key_down(&mut host, |h| {
        drive_ime_begin_key_down(h);
        drive_ime_insert_text(h, "x".into(), Utf16Range::new(0, 0));
        drive_ime_insert_text(h, "q".into(), Utf16Range::NOT_FOUND);
        drive_ime_finish_key_down(h, Some(press('x')));
    });

    let replace = Event::ImeReplace {
        range: (0, 0),
        text: "x".into(),
    };
    assert_eq!(*a.events.borrow(), vec![replace]);
    assert_eq!(
        *b.events.borrow(),
        vec![press('z'), Event::Text("z".into())]
    );
}

#[test]
fn nested_key_press_during_the_outer_finish_drops_the_outer_text() {
    let (a_widget, a) = Probe::new(Role::TextField, "");
    let mut host = ProbeHost::new(vec![a_widget], a.id);
    host.nested = Some(Box::new(|h: &mut ProbeHost| {
        drive_ime_key_down(h, |h| type_key(h, 'z'));
    }));

    drive_ime_key_down(&mut host, |h| type_key(h, 'x'));
    let inner = vec![press('x'), press('z'), Event::Text("z".into())];
    assert_eq!(*a.events.borrow(), inner);

    a.events.borrow_mut().clear();
    drive_ime_key_down(&mut host, |h| type_key(h, 'y'));
    assert_eq!(
        *a.events.borrow(),
        vec![press('y'), Event::Text("y".into())]
    );
}

#[test]
fn nested_key_press_unwinding_past_its_bracket_still_aborts_the_outer_one() {
    let (a_widget, a) = Probe::new(Role::TextField, "");
    let (b_widget, b) = Probe::new(Role::TextField, "");
    b.on(On::KeyDown, Act::Panic);
    let mut host = ProbeHost::new(vec![a_widget, b_widget], a.id);
    let b_id = b.id;
    // The nested press panics in B, and the catcher sits outside its bracket.
    host.nested = Some(Box::new(move |h: &mut ProbeHost| {
        assert!(h.app.set_focus(Some(b_id)).0);
        catch_host_panic((), h, |h| drive_ime_key_down(h, |h| type_key(h, 'z')));
    }));

    drive_ime_key_down(&mut host, |h| {
        drive_ime_begin_key_down(h);
        drive_ime_insert_text(h, "x".into(), Utf16Range::new(0, 0));
        drive_ime_insert_text(h, "q".into(), Utf16Range::NOT_FOUND);
        drive_ime_finish_key_down(h, Some(press('x')));
    });
    assert_eq!(*b.events.borrow(), vec![press('z')]);
}
