#![forbid(unsafe_code)]

use ofw_mac::text_input::*;
use ofw_ui::{A11yAction, A11yResult, A11yValue, App, NodeId, TextField, Theme};

const RAW: &str = "A\u{E0100}BC";
const NONE: Utf16Range = Utf16Range::NOT_FOUND;
const B: Utf16Range = Utf16Range::new(3, 1);

fn field(limit: usize) -> (App, ImeState, NodeId) {
    let id = NodeId::next();
    let field = TextField::new().with_id(id).max_chars(limit);
    let mut app = App::new(Box::new(field), Theme::light());
    assert!(app.set_focus(Some(id)).0);
    (app, ImeState::new(), id)
}

fn display(app: &App, id: NodeId) -> String {
    app.a11y_snapshot()
        .node(id)
        .unwrap()
        .text
        .as_ref()
        .unwrap()
        .value
        .clone()
}

#[test]
fn replace_after_accessibility_materializes_a_mark() {
    let (mut app, mut ime, id) = field(4);
    drive_set_marked_text(&mut app, &mut ime, RAW.into(), NONE, NONE);
    assert_eq!(
        app.perform_a11y(id, A11yAction::SetCaret(1), None).0,
        A11yResult::Handled
    );
    assert!(drive_sync_focus(&mut app, &mut ime));
    drive_insert_text(&mut app, &mut ime, "Z".into(), B);
    assert_eq!(display(&app, id), "A◊ZC");
}

fn capped_insert(early: bool) {
    let (mut app, mut ime, id) = field(4);
    drive_insert_text(&mut app, &mut ime, RAW.into(), NONE);
    assert!(drive_begin_key_down(&mut app, &mut ime));
    drive_insert_text(&mut app, &mut ime, "x".into(), NONE);
    if !early {
        drive_finish_key_down(&mut app, &mut ime, None);
    }
    drive_insert_text(&mut app, &mut ime, "Z".into(), B);
    if early {
        drive_finish_key_down(&mut app, &mut ime, None);
    }
    assert_eq!(display(&app, id), "A◊ZC");
}

#[test]
fn replace_after_capped_key_down() {
    capped_insert(false);
}

#[test]
fn replace_after_early_flush_of_capped_text() {
    capped_insert(true);
}

#[test]
fn replace_after_same_length_edit_with_identical_display() {
    let (mut app, mut ime, id) = field(4);
    drive_insert_text(&mut app, &mut ime, "A◊BC".into(), NONE);
    let value = Some(A11yValue::Text(RAW.into()));
    assert_eq!(
        app.perform_a11y(id, A11yAction::SetText, value).0,
        A11yResult::Handled
    );
    assert_eq!(display(&app, id), "A◊BC");
    drive_insert_text(&mut app, &mut ime, "Z".into(), B);
    assert_eq!(display(&app, id), "A◊ZC");
}

#[test]
fn native_queries_use_one_document_and_leave_accessibility_filtered() {
    let (mut app, mut ime, id) = field(8);
    drive_insert_text(&mut app, &mut ime, RAW.into(), NONE);
    assert_eq!(display(&app, id), "A◊BC");
    let doc = app.ime_text().unwrap();
    assert_eq!(
        substring_from_snapshot(&doc, Utf16Range::new(0, 5))
            .unwrap()
            .0,
        RAW
    );
    assert_eq!(selected_range_from_snapshot(&doc), Utf16Range::new(5, 0));
    let cell = doc.info().char_bounds[2];
    assert_eq!(first_rect_from_snapshot(&doc, B), (cell, B));
    assert_eq!(
        character_index_from_snapshot(&doc, cell.origin()),
        B.location
    );
    drive_set_marked_text(&mut app, &mut ime, RAW.into(), Utf16Range::new(3, 0), NONE);
    let doc = app.ime_text().unwrap();
    assert_eq!(
        marked_range_from_snapshot(&doc, &ime),
        Utf16Range::new(5, 5)
    );
    assert_eq!(selected_range_from_snapshot(&doc), Utf16Range::new(8, 0));
    assert_eq!(display(&app, id), "A◊BCA◊BC");
}

#[test]
fn refusing_a_commit_restores_the_selection_before_explicit_marks() {
    let id = NodeId::next();
    let field = TextField::new()
        .with_id(id)
        .with_value("abcd")
        .with_validator(|s| {
            if s.contains('!') {
                Err("Refused.")
            } else {
                Ok(())
            }
        });
    let mut app = App::new(Box::new(field), Theme::light());
    assert!(app.set_focus(Some(id)).0);
    app.perform_a11y(id, A11yAction::SetSelection(1, 3), None);
    let mut ime = ImeState::new();
    let before = app.a11y_snapshot().node(id).unwrap().text.clone().unwrap();
    let first = Utf16Range::new(0, 2);
    drive_set_marked_text(&mut app, &mut ime, "XX".into(), NONE, first);
    drive_set_marked_text(&mut app, &mut ime, "Y".into(), NONE, Utf16Range::new(1, 2));
    assert_eq!(display(&app, id), "XYd");
    drive_insert_text(&mut app, &mut ime, "!".into(), NONE);
    assert!(!ime.has_marked_text());
    let snap = app.a11y_snapshot();
    let after = snap.node(id).unwrap().text.as_ref().unwrap();
    assert_eq!(after.value, before.value);
    assert_eq!(after.selection, before.selection);
    assert_eq!(after.caret, before.caret);
    assert_eq!(after.marked_range, None);
}

#[test]
fn selection_inside_a_mark_survives_utf16_conversion_and_truncation() {
    let (mut app, mut ime, id) = field(4);
    drive_insert_text(&mut app, &mut ime, "pq".into(), NONE);
    app.perform_a11y(id, A11yAction::SetSelection(1, 2), None);
    let selected = Utf16Range::new(1, 2);
    drive_set_marked_text(&mut app, &mut ime, "A😀B".into(), selected, NONE);
    let doc = app.ime_text().unwrap();
    assert_eq!(selected_range_from_snapshot(&doc), Utf16Range::new(2, 2));
    assert_eq!(doc.info().selection, (2, 3));
    let end = Utf16Range::new(1, 8);
    drive_set_marked_text(
        &mut app,
        &mut ime,
        "A😀BC".into(),
        end,
        Utf16Range::new(1, 4),
    );
    let doc = app.ime_text().unwrap();
    assert_eq!(doc.info().value, "pA😀B");
    assert_eq!(selected_range_from_snapshot(&doc), Utf16Range::new(2, 3));
    drive_discard_composition(&mut app, &mut ime);
    assert_eq!(app.ime_text().unwrap().info().selection, (1, 2));
}

#[test]
fn a_scrolled_out_cell_is_not_an_input_method_hit() {
    let id = NodeId::next();
    let field = TextField::new()
        .with_id(id)
        .width(40.)
        .with_value("abcdefghijklmno");
    let mut app = App::new(Box::new(field), Theme::light());
    assert!(app.set_focus(Some(id)).0);
    let doc = app.ime_text().unwrap();
    let cell = doc.info().char_bounds[0];
    assert!(cell.right() < doc.bounds().x);
    assert_eq!(
        character_index_from_snapshot(&doc, cell.origin()),
        NS_NOT_FOUND
    );
    let last = doc.info().char_bounds.last().unwrap();
    assert_eq!(character_index_from_snapshot(&doc, last.origin()), 14);
}

#[test]
fn low_level_focus_sync_collects_a_deferred_cancel_once() {
    let (mut app, mut ime, id) = field(4);
    drive_set_marked_text(&mut app, &mut ime, "a".into(), NONE, NONE);
    app.perform_a11y(id, A11yAction::SetCaret(0), None);
    let snap = app.a11y_snapshot();
    assert!(ime.insert_text(&snap, "b".into(), NONE).is_empty());
    assert!(ime.sync_focus(Some(id)));
    assert!(!ime.sync_focus(Some(id)));
    assert!(!ime.insert_text(&snap, "c".into(), NONE).is_empty());
}

#[test]
fn materializing_a_mark_keeps_the_command_for_that_field() {
    use ofw_ui::{Column, Event, Key, Mods};
    let first = NodeId::next();
    let second = NodeId::next();
    let root = Column::new()
        .push(TextField::new().with_id(first))
        .push(TextField::new().with_id(second));
    let mut app = App::new(Box::new(root), Theme::light());
    assert!(app.set_focus(Some(first)).0);
    let mut ime = ImeState::new();
    drive_set_marked_text(&mut app, &mut ime, "a".into(), NONE, NONE);
    assert!(drive_begin_key_down(&mut app, &mut ime));
    app.perform_a11y(first, A11yAction::SetCaret(0), None);
    ime.do_command();
    let tab = Event::Key {
        key: Key::Tab,
        mods: Mods::NONE,
        down: true,
    };
    drive_finish_key_down(&mut app, &mut ime, Some(tab));
    assert_eq!(app.focus(), Some(second));
}

#[test]
fn a_refused_flush_ends_the_press_even_after_the_caret_moves() {
    let id = NodeId::next();
    let field = TextField::new()
        .with_id(id)
        .with_value("a")
        .with_validator(|s| (!s.starts_with('x')).then_some(()).ok_or("Refused."));
    let mut app = App::new(Box::new(field), Theme::light());
    assert!(app.set_focus(Some(id)).0);
    let mut ime = ImeState::new();
    assert!(drive_begin_key_down(&mut app, &mut ime));
    drive_insert_text(&mut app, &mut ime, "x".into(), NONE);
    app.perform_a11y(id, A11yAction::SetCaret(0), None);
    drive_insert_text(&mut app, &mut ime, "b".into(), Utf16Range::new(0, 1));
    drive_insert_text(&mut app, &mut ime, "c".into(), NONE);
    drive_finish_key_down(&mut app, &mut ime, None);
    assert_eq!(display(&app, id), "a");
    assert_eq!(
        app.a11y_snapshot().node(id).unwrap().description.as_deref(),
        Some("Refused.")
    );
    assert!(drive_begin_key_down(&mut app, &mut ime));
    drive_insert_text(&mut app, &mut ime, "b".into(), NONE);
    drive_finish_key_down(&mut app, &mut ime, None);
    assert_eq!(display(&app, id), "ba");
}

#[test]
fn edit_commands_use_the_selection_inside_the_mark() {
    use ofw_mac::menu::{CMD_COPY, CMD_CUT, CMD_PASTE};
    for (command, expected) in [(CMD_PASTE, "AXC"), (CMD_CUT, "AC"), (CMD_COPY, "ABC")] {
        let (mut app, mut ime, id) = field(4);
        drive_set_marked_text(
            &mut app,
            &mut ime,
            "ABC".into(),
            Utf16Range::new(1, 1),
            NONE,
        );
        drive_menu_bar_command(&mut app, &mut ime, command, Some("X".into()));
        assert_eq!(display(&app, id), expected);
        let doc = app.ime_text().unwrap();
        assert_eq!(doc.info().marked_range, None);
        if command == CMD_COPY {
            assert_eq!(doc.info().selection, (1, 2));
        }
    }
}

#[test]
fn unmark_preserves_an_interior_caret_but_insert_text_moves_it() {
    for unmark in [true, false] {
        let (mut app, mut ime, _) = field(4);
        drive_set_marked_text(
            &mut app,
            &mut ime,
            "ABC".into(),
            Utf16Range::new(1, 0),
            NONE,
        );
        if unmark {
            drive_unmark_text(&mut app, &mut ime);
        } else {
            drive_insert_text(&mut app, &mut ime, "ABC".into(), NONE);
        }
        let doc = app.ime_text().unwrap();
        assert_eq!(doc.info().caret, if unmark { 1 } else { 3 });
        let field = (app.root() as &dyn std::any::Any)
            .downcast_ref::<TextField>()
            .unwrap();
        assert!(field.committed_preedit());
    }
}
