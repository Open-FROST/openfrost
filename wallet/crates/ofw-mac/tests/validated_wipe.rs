//! Check both the original edit and any copies freed while refusing it.
#[path = "common/wipe_scan.rs"]
mod wipe_scan;

use ofw_mac::text_input::{drive_insert_text, drive_set_marked_text, ImeState, Utf16Range};
use ofw_ui::{A11yAction, A11yValue, App, Event, TextField, Theme, Widget};
use wipe_scan::{frees_unwiped_secret, secret_is_live, secret_string};

fn field() -> TextField {
    TextField::new().with_validator(|s| {
        if s.is_empty() {
            Ok(())
        } else {
            Err("Refused.")
        }
    })
}

#[test]
fn refused_edits_release_no_unwiped_text() {
    let input = field();
    let id = input.id();
    let mut app = App::new(Box::new(input), Theme::light());
    assert!(app.set_focus(Some(id)).0);
    let mut ime = ImeState::new();
    let leaked = frees_unwiped_secret(|| {
        let none = Utf16Range::NOT_FOUND;
        drive_set_marked_text(&mut app, &mut ime, secret_string(), none, none);
        drive_insert_text(&mut app, &mut ime, secret_string(), none);
        app.handle(Event::Paste(secret_string()));
        app.handle(Event::ImeCommit(secret_string()));
        let action = A11yAction::InsertText {
            at: 0,
            text: secret_string(),
        };
        app.perform_a11y(id, action, None);
        app.perform_a11y(
            id,
            A11yAction::SetText,
            Some(A11yValue::Text(secret_string().into())),
        );
        field().set_value(secret_string());
        assert!(!secret_is_live());
    });
    assert!(!ime.has_marked_text());
    assert!(!leaked);
}

#[test]
fn direct_accessibility_refusals_also_wipe_on_early_returns() {
    let mut input = field().read_only(true);
    let leaked = frees_unwiped_secret(|| {
        let value = Some(A11yValue::Text(secret_string().into()));
        input.perform_a11y(input.id(), A11yAction::SetText, value);
        let action = A11yAction::ReplaceText {
            range: (0, 0),
            text: secret_string(),
        };
        let mut disabled = field().disabled(true);
        disabled.perform_a11y(disabled.id(), action, None);
        assert!(!secret_is_live());
    });
    assert!(!leaked);
}

#[test]
fn truncating_or_replacing_a_prefill_wipes_its_old_storage() {
    assert!(!frees_unwiped_secret(|| {
        let _short = TextField::new().with_value(secret_string()).max_chars(3);
        let mut full = TextField::new().with_value(secret_string());
        full.set_value("replacement");
        let _unchanged = TextField::new().with_value(secret_string()).max_chars(100);
    }));
}

#[test]
fn ignored_text_and_paste_are_wiped_at_dispatch() {
    let targets: [Box<dyn Widget>; 3] = [
        Box::new(field().read_only(true)),
        Box::new(field().disabled(true)),
        Box::new(ofw_ui::Button::new("Focus")),
    ];
    for target in targets {
        let id = target.id();
        let mut app = App::new(target, Theme::light());
        let _ = app.set_focus(Some(id));
        assert!(!frees_unwiped_secret(|| {
            app.handle(Event::Text(secret_string()));
            app.deliver_to(id, Event::Paste(secret_string()));
            app.handle(Event::ImeCommit(secret_string()));
        }));
    }
}

#[test]
fn irrelevant_accessibility_payloads_are_wiped() {
    let button = ofw_ui::Button::new("Focus");
    let id = button.id();
    let mut app = App::new(Box::new(button), Theme::light());
    assert!(!frees_unwiped_secret(|| {
        app.perform_a11y(
            id,
            A11yAction::Focus,
            Some(A11yValue::Text(secret_string().into())),
        );
    }));
}

#[test]
fn refused_explicit_marks_wipe_the_whole_edit() {
    let input = field();
    let id = input.id();
    let mut app = App::new(Box::new(input), Theme::light());
    assert!(app.set_focus(Some(id)).0);
    let mut ime = ImeState::new();
    let leaked = frees_unwiped_secret(|| {
        let none = Utf16Range::NOT_FOUND;
        let range = Utf16Range::new(0, 0);
        drive_set_marked_text(&mut app, &mut ime, secret_string(), none, range);
        app.handle(Event::ImePreeditRange {
            text: secret_string(),
            range: Some((0, 0)),
            selection: (0, 0),
        });
        assert!(!secret_is_live());
    });
    assert!(!ime.has_marked_text());
    assert!(!leaked);
}
