use ofw_mac::text_input::{drive_insert_text, drive_set_marked_text, ImeState, Utf16Range};
#[path = "common/wipe_scan.rs"]
mod wipe_scan;

use ofw_ui::{A11yAction, A11yResult, App, Event, TextField, Theme, Widget};
use wipe_scan::{frees_unwiped_secret, secret_is_live, secret_string};

#[test]
fn growing_a_replacement_wipes_the_previous_storage() {
    for composing in [true, false] {
        let field = TextField::new();
        let id = field.id();
        let mut app = App::new(Box::new(field), Theme::light());
        assert!(app.set_focus(Some(id)).0);
        let text = secret_string();
        let len = text.len();
        app.handle(if composing {
            Event::ImePreedit { text, caret: len }
        } else {
            Event::Text(text)
        });
        // Scan just the field edit. The published display also contains the marker.
        let _ = app.update_root(|field, _| {
            let action = A11yAction::ReplaceText {
                range: (0, len),
                text: "x".repeat(len * 2),
            };
            assert!(!frees_unwiped_secret(|| {
                assert_eq!(field.perform_a11y(id, action, None), A11yResult::Handled);
                assert!(!secret_is_live());
            }));
        });
    }
}

#[test]
fn unchanged_compositions_do_not_report_changes() {
    let count = std::rc::Rc::new(std::cell::Cell::new(0));
    let changes = count.clone();
    let input = TextField::new()
        .with_value("abc")
        .on_change(move |_| changes.set(changes.get() + 1));
    let mut app = App::new(Box::new(input), Theme::light());
    let id = app.root().id();
    assert!(app.set_focus(Some(id)).0);
    let mut ime = ImeState::new();
    let range = Utf16Range::new(1, 1);
    let none = Utf16Range::NOT_FOUND;
    for replacement in [none, range] {
        drive_set_marked_text(&mut app, &mut ime, "X".into(), none, range);
        drive_insert_text(&mut app, &mut ime, "b".into(), replacement);
        assert_eq!(app.ime_text().unwrap().info().value, "abc");
        assert_eq!(count.get(), 0);
    }
    drive_set_marked_text(&mut app, &mut ime, "X".into(), none, range);
    let action = A11yAction::ReplaceText {
        range: (1, 2),
        text: "b".into(),
    };
    assert_eq!(app.perform_a11y(id, action, None).0, A11yResult::Handled);
    assert_eq!(app.ime_text().unwrap().info().value, "abc");
    assert_eq!(count.get(), 0);
    app.handle(Event::Text("!".into()));
    assert_eq!(count.get(), 1);
}
