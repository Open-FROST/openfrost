//! These tests hold the rule that the debug form of an input event, an accessibility action or an
//! accessibility value never shows the text it carries.

use ofw_ui::{A11yAction, A11yValue, Event, Mods, MouseButton, Point};

const SECRET: &str = "hunter2";

#[test]
fn text_events_print_no_text() {
    let preedit = Event::ImePreedit {
        text: SECRET.into(),
        caret: SECRET.len(),
    };
    assert_eq!(format!("{:?}", Event::Text(SECRET.into())), "Text(..)");
    assert_eq!(format!("{preedit:?}"), "ImePreedit { .. }");
    assert_eq!(
        format!("{:?}", Event::ImeCommit(SECRET.into())),
        "ImeCommit(..)"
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
    let mods = "Mods { shift: false, ctrl: false, alt: false, cmd: false }";
    let expected = format!(
        "MouseDown {{ at: Point {{ x: 1.0, y: 2.0 }}, button: Left, mods: {mods}, clicks: 1 }}"
    );
    assert_eq!(format!("{down:?}"), expected);
    assert_eq!(
        format!("{:?}", A11yAction::SetSelection(1, 3)),
        "SetSelection(1, 3)"
    );
    assert_eq!(format!("{:?}", A11yAction::Press), "Press");
    let amount = A11yValue::int(1_000, "1,000 sats");
    assert_eq!(
        format!("{amount:?}"),
        "Int { value: Some(1000), text: \"1,000 sats\" }"
    );
}
