//! Regression tests for Commit 2 IME hardening (reentrancy, blur, reconciliation, panic, UTF-16).

mod common;

use std::panic::{catch_unwind, AssertUnwindSafe};

use common::host::ProbeHost;
use common::probe::{Act, On, Probe};
use ofw_mac::secure::{plan_key_down, KeyDownPlan, SecureInputState};
use ofw_mac::text_input::{
    drive_ime_batch, drive_ime_begin_key_down, drive_ime_finish_key_down, drive_ime_insert_text,
    drive_ime_key_down, drive_ime_set_marked_text, drive_ime_unmark_text, drive_set_marked_text,
    drive_unmark_text, sync_focus_state, ImeState, Utf16Range,
};
use ofw_ui::{A11yAction, App, Button, Column, Event, Key, Mods, NodeId, Role, TextField, Theme};

#[test]
fn flush_pending_step_stops_on_nested_composition_without_clearing_it() {
    let (a_widget, a) = Probe::new(Role::TextField, "");
    let mut host = ProbeHost::new(vec![a_widget], a.id);
    drive_ime_key_down(&mut host, |h| {
        assert!(drive_ime_begin_key_down(h));
        drive_ime_insert_text(h, "a".into(), Utf16Range::NOT_FOUND);
        h.nested = Some(Box::new(|nested_h: &mut ProbeHost| {
            drive_ime_key_down(nested_h, |inner| {
                assert!(drive_ime_begin_key_down(inner));
                drive_ime_set_marked_text(
                    inner,
                    "ha".into(),
                    Utf16Range::new(2, 0),
                    Utf16Range::NOT_FOUND,
                );
                drive_ime_finish_key_down(inner, None);
            });
        }));
        drive_ime_set_marked_text(
            h,
            "stale".into(),
            Utf16Range::new(5, 0),
            Utf16Range::new(0, 1),
        );
        drive_ime_finish_key_down(h, None);
    });
    assert_eq!(host.ime.marked_text(), Some("ha"));
    assert_eq!(*a.preedit.borrow(), "ha");
}

#[test]
fn begin_key_down_refuses_ime_when_focus_is_secure() {
    let (s_widget, s) = Probe::new(Role::SecureTextField, "");
    let mut host = ProbeHost::new(vec![s_widget], s.id);
    drive_ime_key_down(&mut host, |h| {
        assert!(!drive_ime_begin_key_down(h));
    });
}

#[test]
fn direct_secure_batch_drops_events_if_focused_field_turns_plain_before_delivery() {
    let (s_widget, s) = Probe::new(Role::SecureTextField, "");
    let mut host = ProbeHost::new(vec![s_widget], s.id);
    let key_s = Event::Key {
        key: Key::Char('s'),
        mods: Mods::NONE,
        down: true,
    };
    let KeyDownPlan::Direct(batch) =
        plan_key_down(&host.app.a11y_snapshot(), Some(key_s), Some("s"))
    else {
        panic!("secure field must plan direct batch");
    };
    *s.role.borrow_mut() = Role::TextField;
    let _ = host.app.update_root(|_, _| ());
    drive_ime_batch(&mut host, batch);
    assert!(s.events.borrow().is_empty());
}

#[test]
fn window_blur_aborts_pending_plain_insert_without_marked_text() {
    let (a_widget, a) = Probe::new(Role::TextField, "");
    let mut host = ProbeHost::new(vec![a_widget], a.id);
    let key_a = Event::Key {
        key: Key::Char('a'),
        mods: Mods::NONE,
        down: true,
    };
    drive_ime_key_down(&mut host, |h| {
        assert!(drive_ime_begin_key_down(h));
        drive_ime_insert_text(h, "a".into(), Utf16Range::NOT_FOUND);
        h.ime.abort_on_blur();
        drive_ime_finish_key_down(h, Some(key_a));
    });
    assert!(a.events.borrow().is_empty());
}

fn field_text(app: &App, id: NodeId) -> Option<String> {
    app.a11y_snapshot()
        .node(id)
        .and_then(|n| n.text.clone())
        .map(|t| t.value)
}

#[test]
fn same_field_a11y_selection_and_max_chars_reconcile_ime_marked_state() {
    let id = NodeId::next();
    let field = TextField::new().with_id(id).with_name("Memo").max_chars(3);
    let mut app = App::new(Box::new(Column::new().push(field)), Theme::light());
    assert!(app.set_focus(Some(id)).0);
    let mut ime = ImeState::new();
    let mut secure = SecureInputState::new();
    let nf = Utf16Range::NOT_FOUND;

    drive_set_marked_text(&mut app, &mut ime, "ni".into(), Utf16Range::new(2, 0), nf);
    assert!(!sync_focus_state(
        &mut app,
        &mut ime,
        &mut secure,
        &mut Vec::new()
    ));
    let (_, mut fx) = app.perform_a11y(id, A11yAction::SetCaret(1), None);
    assert!(sync_focus_state(&mut app, &mut ime, &mut secure, &mut fx));
    assert!(!ime.has_marked_text());
    drive_unmark_text(&mut app, &mut ime);
    assert_eq!(field_text(&app, id).as_deref(), Some("ni"));

    drive_set_marked_text(&mut app, &mut ime, "xyz".into(), Utf16Range::new(3, 0), nf);
    assert_eq!(ime.marked_text(), Some("x"));
    drive_unmark_text(&mut app, &mut ime);
    assert_eq!(field_text(&app, id).as_deref(), Some("nxi"));
    drive_set_marked_text(&mut app, &mut ime, "q".into(), Utf16Range::new(1, 0), nf);
    assert!(!ime.has_marked_text());
}

#[test]
fn panic_recovery_returns_owner_and_cancels_widget_preedit() {
    let id = NodeId::next();
    let field = TextField::new().with_id(id).with_name("Memo");
    let mut app = App::new(Box::new(Column::new().push(field)), Theme::light());
    assert!(app.set_focus(Some(id)).0);
    let mut ime = ImeState::new();
    drive_set_marked_text(
        &mut app,
        &mut ime,
        "kanji".into(),
        Utf16Range::new(5, 0),
        Utf16Range::NOT_FOUND,
    );
    let owner = ime.clear_after_panic();
    assert_eq!(owner, Some(id));
    let _ = app.cancel_composition(owner.unwrap());
    let snap = app.a11y_snapshot();
    let info = snap.node(id).and_then(|n| n.text.as_ref()).unwrap();
    assert_eq!(info.value, "");
    assert_eq!(info.marked_range, None);
}

#[test]
fn astral_display_sanitization_keeps_utf16_replacement_offsets_accurate() {
    let id = NodeId::next();
    let field = TextField::new().with_id(id).with_name("Memo");
    let mut app = App::new(Box::new(Column::new().push(field)), Theme::light());
    assert!(app.set_focus(Some(id)).0);
    let mut ime = ImeState::new();
    let text = "A\u{E0100}BC".to_string();
    let snap0 = app.a11y_snapshot();
    for mut ev in ime.insert_text(&snap0, text, Utf16Range::NOT_FOUND) {
        let _ = app.handle_event_mut(&mut ev);
    }
    let snap1 = app.a11y_snapshot();
    let display = &snap1.node(id).unwrap().text.as_ref().unwrap().value;
    assert_eq!(display, "A\u{25CA}BC");
    let events = ime.insert_text(&snap1, "Z".into(), Utf16Range::new(3, 1));
    assert_eq!(
        events,
        vec![Event::ImeReplace {
            range: (2, 3),
            text: "Z".into(),
        }]
    );
}

#[test]
fn unmark_text_without_marked_text_does_not_flush_pending_plain_insert() {
    let (a_widget, a) = Probe::new(Role::TextField, "");
    let mut host = ProbeHost::new(vec![a_widget], a.id);
    drive_ime_key_down(&mut host, |h| {
        assert!(drive_ime_begin_key_down(h));
        drive_ime_insert_text(h, "a".into(), Utf16Range::NOT_FOUND);
        drive_ime_unmark_text(h);
        assert!(a.events.borrow().is_empty());
        drive_ime_finish_key_down(
            h,
            Some(Event::Key {
                key: Key::Char('a'),
                mods: Mods::NONE,
                down: true,
            }),
        );
    });
    assert_eq!(a.events.borrow().len(), 2);
}

#[test]
fn reconcile_post_preedit_clears_read_only_field_and_button() {
    let (ro_id, btn_id) = (NodeId::next(), NodeId::next());
    let ro = TextField::new()
        .with_id(ro_id)
        .with_name("RO")
        .read_only(true);
    let btn = Button::new("OK").with_id(btn_id);
    let mut app = App::new(Box::new(Column::new().push(ro).push(btn)), Theme::light());
    let mut ime = ImeState::new();
    let (sel, nf) = (Utf16Range::new(2, 0), Utf16Range::NOT_FOUND);
    assert!(app.set_focus(Some(ro_id)).0);
    drive_set_marked_text(&mut app, &mut ime, "ni".into(), sel, nf);
    assert!(!ime.has_marked_text());
    assert!(app.set_focus(Some(btn_id)).0);
    drive_set_marked_text(&mut app, &mut ime, "ni".into(), sel, nf);
    assert!(!ime.has_marked_text());
}

#[test]
fn panic_during_ime_commit_preserves_owner_for_recovery() {
    let (widget, probe) = Probe::new(Role::TextField, "");
    probe.on(On::Commit, Act::Panic);
    let mut host = ProbeHost::new(vec![widget], probe.id);
    let caret = Utf16Range::new(5, 0);
    drive_ime_set_marked_text(&mut host, "kanji".into(), caret, Utf16Range::NOT_FOUND);
    let commit = catch_unwind(AssertUnwindSafe(|| drive_ime_unmark_text(&mut host)));
    assert!(commit.is_err(), "the widget panics on the commit");
    // The native panic boundary recovers this way and cancels the owner it gets back.
    host.app.republish();
    assert_eq!(host.ime.clear_after_panic(), Some(probe.id));
    drop(host.app.cancel_composition(probe.id));
    let cancelled = |ev: &Event| matches!(ev, Event::ImePreedit { text, .. } if text.is_empty());
    assert!(probe.events.borrow().last().is_some_and(cancelled));
}

#[test]
fn refusing_plain_and_marked_edits_preserves_committed_utf16_offsets() {
    for marks in [0, 1, 2] {
        let id = NodeId::next();
        let field = TextField::new().with_id(id).with_validator(|s| {
            if s.contains('!') {
                Err("Refused.")
            } else {
                Ok(())
            }
        });
        let mut app = App::new(Box::new(field), Theme::light());
        assert!(app.set_focus(Some(id)).0);
        let mut ime = ImeState::new();
        let none = Utf16Range::NOT_FOUND;
        let insert = ofw_mac::text_input::drive_insert_text;
        insert(&mut app, &mut ime, "A\u{E0100}BC".into(), none);
        for mark in ["a", "longer"].into_iter().take(marks) {
            drive_set_marked_text(&mut app, &mut ime, mark.into(), none, none);
        }
        insert(&mut app, &mut ime, "!".into(), none);
        assert!(!ime.has_marked_text());
        insert(&mut app, &mut ime, "Z".into(), Utf16Range::new(3, 1));
        let tree = app.a11y_snapshot();
        assert_eq!(tree.node(id).unwrap().text.as_ref().unwrap().value, "A◊ZC");
    }
}

#[test]
fn an_explicit_mark_restores_widths_after_its_committed_deletion() {
    use ofw_mac::text_input::{drive_begin_key_down, drive_finish_key_down, drive_insert_text};
    let id = NodeId::next();
    let field = TextField::new().with_id(id).with_validator(|s| {
        if s.contains('!') {
            Err("Refused.")
        } else {
            Ok(())
        }
    });
    let mut app = App::new(Box::new(field), Theme::light());
    assert!(app.set_focus(Some(id)).0);
    let mut ime = ImeState::new();
    let none = Utf16Range::NOT_FOUND;
    assert!(drive_begin_key_down(&mut app, &mut ime));
    drive_insert_text(&mut app, &mut ime, "XA\u{e0100}BC".into(), none);
    drive_finish_key_down(&mut app, &mut ime, None);
    let first = Utf16Range::new(0, 1);
    drive_set_marked_text(&mut app, &mut ime, "mark".into(), none, first);
    drive_insert_text(&mut app, &mut ime, "!".into(), none);
    drive_insert_text(&mut app, &mut ime, "Z".into(), Utf16Range::new(3, 1));
    let tree = app.a11y_snapshot();
    assert_eq!(tree.node(id).unwrap().text.as_ref().unwrap().value, "A◊ZC");
}
