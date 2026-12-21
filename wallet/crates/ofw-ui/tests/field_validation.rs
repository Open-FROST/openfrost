#![forbid(unsafe_code)]

use ofw_ui::{A11yAction, A11yResult, App, AppEffect, Event, Key, Mods, TextField, Theme, Widget};
use std::cell::Cell;
use std::rc::Rc;

const REASON: &str = "Use another value.";

fn validate(text: &str) -> Result<(), &'static str> {
    match text {
        "denied" => Err(REASON),
        _ => Ok(()),
    }
}

#[test]
fn the_hook_checks_initial_and_bounded_values_in_either_builder_order() {
    for field in [
        TextField::new()
            .with_validator(validate)
            .with_value("denied"),
        TextField::new()
            .with_value("denied")
            .with_validator(validate),
        TextField::new()
            .with_validator(validate)
            .max_chars(6)
            .with_value("denied!"),
    ] {
        assert_eq!(field.value(), "");
        assert_eq!(field.validation_error(), Some(REASON));
    }
    let field = TextField::new()
        .with_validator(validate)
        .with_value("denied!")
        .max_chars(6);
    assert_eq!(field.value(), "denied!");
    assert_eq!(field.validation_error(), Some(REASON));
}

#[test]
fn a_refused_cut_preserves_selection_and_skips_the_change_handler() {
    let changed = Rc::new(Cell::new(false));
    let flag = changed.clone();
    let mut field = TextField::new()
        .with_validator(validate)
        .with_value("den-ied")
        .on_change(move |_| flag.set(true));
    let id = field.id();
    field.perform_a11y(id, A11yAction::SetSelection(3, 4), None);
    let mut app = App::new(Box::new(field), Theme::light());
    assert!(app.set_focus(Some(id)).0);
    let effects = app.handle(Event::Key {
        down: true,
        key: Key::Char('x'),
        mods: Mods {
            cmd: true,
            ..Mods::NONE
        },
    });
    assert!(!changed.get());
    assert!(!effects.iter().any(|e| matches!(e, AppEffect::Clipboard(_))));
    assert!(effects
        .iter()
        .any(|e| matches!(e, AppEffect::Announce(a) if a.text == REASON)));
    let snap = app.a11y_snapshot();
    let info = snap.node(id).unwrap().text.as_ref().unwrap();
    assert_eq!(info.selection, (3, 4));
    assert_eq!(info.value, "den-ied");
}

#[test]
fn direct_accessibility_edits_check_the_complete_value() {
    let mut field = TextField::new().with_validator(validate).with_value("den");
    let id = field.id();
    let edit = A11yAction::InsertText {
        at: 3,
        text: "ied".into(),
    };
    assert_eq!(field.perform_a11y(id, edit, None), A11yResult::Rejected);
    assert_eq!(field.value(), "den");
    assert_eq!(field.validation_error(), Some(REASON));
    field.set_value("allowed");
    assert_eq!(field.value(), "allowed");
    assert!(field.validation_error().is_none());
}

#[test]
fn registered_decoders_check_the_assembled_text_without_storing_the_decoding() {
    let mut field = TextField::new()
        .with_validator(validate)
        .with_decoders(&[
            |_| None,
            |raw| (raw == "den%ied").then(|| ofw_secret::Secret::from_bytes(b"denied")),
        ])
        .with_value("den");
    let edit = A11yAction::InsertText {
        at: 3,
        text: "%ied".into(),
    };
    assert_eq!(
        field.perform_a11y(field.id(), edit, None),
        A11yResult::Rejected
    );
    assert_eq!(field.value(), "den");
    assert_eq!(field.validation_error(), Some(REASON));
}

#[test]
fn refused_commits_announce_cancellation_without_a_commit_event() {
    use ofw_ui::A11yEvent;
    let field = TextField::new().with_validator(validate).with_value("den");
    let id = field.id();
    let mut app = App::new(Box::new(field), Theme::light());
    assert!(app.set_focus(Some(id)).0);
    let original = app.a11y_snapshot().node(id).unwrap().bounds.h;
    app.handle(Event::ImePreedit {
        text: "ok".into(),
        caret: 2,
    });
    app.take_a11y_events();
    app.handle(Event::ImeCommit("ied".into()));
    let events = app.take_a11y_events();
    assert!(!events
        .iter()
        .any(|e| matches!(e, A11yEvent::CompositionCommitted { .. })));
    assert!(events
        .iter()
        .any(|e| matches!(e, A11yEvent::Announcement(a) if a.text == REASON)));
    assert!(app.a11y_snapshot().node(id).unwrap().bounds.h > original);
    app.handle(Event::Text("y".into()));
    assert_eq!(app.a11y_snapshot().node(id).unwrap().bounds.h, original);
}

#[test]
fn limits_always_apply_to_later_assignments() {
    let mut field = TextField::new()
        .with_validator(|s| if s.is_empty() { Err(REASON) } else { Ok(()) })
        .max_chars(3);
    field.set_value("abcd");
    assert_eq!(field.value(), "abc");
    let mut field = TextField::new()
        .with_validator(validate)
        .with_value("denied!")
        .max_chars(6);
    assert_eq!(field.value(), "denied!");
    field.set_value("accepted");
    assert_eq!(field.value(), "accept");
}

#[test]
fn truncated_edits_check_both_the_proposal_and_the_stored_splice() {
    for (start, piece, cap, at) in [
        ("den", "ied", 5, 3),
        ("ied", "den", 5, 0),
        ("dend", "ie!", 6, 3),
    ] {
        let mut field = TextField::new()
            .with_validator(validate)
            .max_chars(cap)
            .with_value(start);
        let action = A11yAction::InsertText {
            at,
            text: piece.into(),
        };
        assert_eq!(
            field.perform_a11y(field.id(), action, None),
            A11yResult::Rejected
        );
        assert_eq!(field.value(), start);
        assert_eq!(field.validation_error(), Some(REASON));
    }
}
