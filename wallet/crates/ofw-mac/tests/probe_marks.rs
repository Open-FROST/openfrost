mod common;
use common::probe::Probe;
use ofw_mac::text_input::*;
use ofw_ui::{App, Role, Theme};

#[test]
fn common_probe_keeps_the_replacement_provisional() {
    let (widget, a) = Probe::new(Role::TextField, "abc");
    let mut app = App::new(Box::new(widget), Theme::light());
    assert!(app.set_focus(Some(a.id)).0);
    let mut ime = ImeState::new();
    for commit in [false, true] {
        drive_set_marked_text(
            &mut app,
            &mut ime,
            "X".into(),
            Utf16Range::NOT_FOUND,
            Utf16Range::new(1, 1),
        );
        assert_eq!(*a.preedit.borrow(), "X");
        assert_eq!(*a.text.borrow(), "abc");
        if commit {
            drive_unmark_text(&mut app, &mut ime);
            assert_eq!(*a.text.borrow(), "aXc");
        } else {
            drive_discard_composition(&mut app, &mut ime);
            assert_eq!(*a.text.borrow(), "abc");
        }
    }
}
