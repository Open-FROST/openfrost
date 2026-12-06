//! These tests hold the rule that no debug form shows typed text. That covers input events and
//! keys, accessibility actions, values and events, and the effects that go back to the platform.

use ofw_ui::{
    A11yAction, A11yEvent, A11yValue, Announcement, AppEffect, Cursor, Event, Key, Mods,
    MouseButton, NodeId, Point,
};

const SECRET: &str = "hunter2";
const MODS: &str = "Mods { shift: false, ctrl: false, alt: false, cmd: false }";

#[test]
fn text_events_print_no_text() {
    let preedit = Event::ImePreedit {
        text: SECRET.into(),
        caret: SECRET.len(),
    };
    let replace = Event::ImeReplace {
        range: (0, 3),
        text: SECRET.into(),
    };
    assert_eq!(format!("{:?}", Event::Text(SECRET.into())), "Text(..)");
    assert_eq!(format!("{:?}", Event::Paste(SECRET.into())), "Paste(..)");
    assert_eq!(format!("{preedit:?}"), "ImePreedit { .. }");
    assert_eq!(
        format!("{:?}", Event::ImeCommit(SECRET.into())),
        "ImeCommit(..)"
    );
    assert_eq!(
        format!("{replace:?}"),
        "ImeReplace { range: (0, 3), text: .. }"
    );
    assert!(!format!("{preedit:#?}").contains(SECRET));
}

#[test]
fn text_actions_and_values_print_no_text() {
    let insert = A11yAction::InsertText {
        at: 2,
        text: SECRET.into(),
    };
    let replace = A11yAction::ReplaceText {
        range: (1, 3),
        text: SECRET.into(),
    };
    assert_eq!(format!("{insert:?}"), "InsertText { at: 2, text: .. }");
    assert_eq!(
        format!("{replace:?}"),
        "ReplaceText { range: (1, 3), text: .. }"
    );
    assert_eq!(format!("{:?}", A11yValue::Text(SECRET.into())), "Text(..)");
}

#[test]
fn events_actions_and_values_without_text_print_their_fields() {
    let down = Event::MouseDown {
        at: Point::new(1.0, 2.0),
        button: MouseButton::Left,
        mods: Mods::NONE,
        clicks: 1,
    };
    let expected = format!(
        "MouseDown {{ at: Point {{ x: 1.0, y: 2.0 }}, button: Left, mods: {MODS}, clicks: 1 }}"
    );
    assert_eq!(format!("{down:?}"), expected);
    assert_eq!(
        format!("{:?}", A11yAction::SetSelection(1, 3)),
        "SetSelection(1, 3)"
    );
    assert_eq!(
        format!("{:?}", A11yAction::ScrollToRow(5_000)),
        "ScrollToRow(5000)"
    );
    assert_eq!(format!("{:?}", A11yAction::Press), "Press");
    assert_eq!(format!("{:?}", Event::MenuCommand(6)), "MenuCommand(6)");
    let amount = A11yValue::int(1_000, "1,000 sats");
    assert_eq!(
        format!("{amount:?}"),
        "Int { value: Some(1000), text: \"1,000 sats\" }"
    );
}

#[test]
fn typed_keys_and_clipboard_effects_print_no_text() {
    let key = Event::Key {
        key: Key::Char('h'),
        mods: Mods::NONE,
        down: true,
    };
    assert_eq!(format!("{:?}", Key::Char('h')), "Char(..)");
    let typed = format!("Key {{ key: Char(..), mods: {MODS}, down: true }}");
    assert_eq!(format!("{key:?}"), typed);
    let copied = AppEffect::Clipboard(SECRET.into());
    assert_eq!(format!("{copied:?}"), "Clipboard(..)");
}

#[test]
fn a11y_text_and_composition_events_print_no_text() {
    let id = NodeId::next();
    let changed = A11yEvent::TextChanged {
        id,
        range: (0, 0),
        inserted: SECRET.into(),
    };
    let updated = A11yEvent::CompositionUpdated {
        id,
        range: (0, 7),
        text: SECRET.into(),
    };
    let committed = A11yEvent::CompositionCommitted {
        id,
        text: SECRET.into(),
    };
    let changed_form = format!("TextChanged {{ id: {id:?}, range: (0, 0), inserted: .. }}");
    assert_eq!(format!("{changed:?}"), changed_form);
    let updated_form = format!("CompositionUpdated {{ id: {id:?}, range: (0, 7), text: .. }}");
    assert_eq!(format!("{updated:?}"), updated_form);
    let committed_form = format!("CompositionCommitted {{ id: {id:?}, text: .. }}");
    assert_eq!(format!("{committed:?}"), committed_form);
}

#[test]
fn keys_events_and_effects_without_text_print_their_fields() {
    let id = NodeId::next();
    let caret = A11yEvent::CaretChanged { id, caret: 3 };
    assert_eq!(format!("{:?}", Key::Tab), "Tab");
    assert_eq!(format!("{:?}", Key::F12), "F12");
    assert_eq!(
        format!("{caret:?}"),
        format!("CaretChanged {{ id: {id:?}, caret: 3 }}")
    );
    let named = A11yEvent::NameChanged(id);
    assert_eq!(format!("{named:?}"), format!("NameChanged({id:?})"));
    assert_eq!(format!("{:?}", AppEffect::Redraw), "Redraw");
    let cursor = AppEffect::SetCursor(Cursor::Text);
    assert_eq!(format!("{cursor:?}"), "SetCursor(Text)");
}

#[test]
fn announcement_debug_prints_length_and_priority_without_text() {
    let ann = Announcement::polite(SECRET);
    let expected = format!(
        "Announcement {{ text_len: {}, priority: Polite }}",
        SECRET.len()
    );
    assert_eq!(format!("{ann:?}"), expected);
    assert!(!format!("{ann:#?}").contains(SECRET));

    let fx = AppEffect::Announce(ann.clone());
    assert_eq!(format!("{fx:?}"), format!("Announce({expected})"));
    let ev = A11yEvent::Announcement(ann);
    assert_eq!(format!("{ev:?}"), format!("Announcement({expected})"));
}
