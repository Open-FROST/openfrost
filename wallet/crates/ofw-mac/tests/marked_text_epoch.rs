//! These tests verify that every change to marked text ends the event batches in flight. A batch
//! built before a nested commit then delivers no stale preedit.

mod common;

use common::host::{Nested, ProbeHost};
use common::probe::Probe;
use ofw_mac::menu::CMD_COPY;
use ofw_mac::text_input::{
    drive_ime_menu_bar_command, drive_ime_set_marked_text, drive_ime_unmark_text, Utf16Range,
};
use ofw_ui::Role;

/// `nested_commits` lists the nested callbacks that commit marked text while focus stays put.
fn nested_commits() -> Vec<Nested> {
    vec![
        Box::new(|h: &mut ProbeHost| drive_ime_unmark_text(h)),
        Box::new(|h: &mut ProbeHost| drive_ime_menu_bar_command(h, CMD_COPY, None)),
    ]
}

#[test]
fn nested_commit_during_a_replace_stops_the_stale_preedit() {
    for nested in nested_commits() {
        let (a_widget, a) = Probe::new(Role::TextField, "e");
        let mut host = ProbeHost::new(vec![a_widget], a.id);
        host.nested = Some(nested);

        let caret = Utf16Range::new(1, 0);
        drive_ime_set_marked_text(&mut host, "é".into(), caret, Utf16Range::new(0, 1));
        assert!(!host.ime.has_marked_text());
        assert_eq!(*a.text.borrow(), "é");
        assert_eq!(*a.preedit.borrow(), "");
    }
}
