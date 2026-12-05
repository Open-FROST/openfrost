mod common;

use std::cell::RefCell;
use std::rc::Rc;

use common::{
    BackgroundComposite, ComboAndNanWidget, CompositeList, ImeCancelField, ReparentWidget,
    TestButton,
};
use ofw_ui::{
    A11yEvent, A11yKey, App, Column, Event, Key, Mods, NodeId, NodeIdMap, Point, Size, Theme,
};

fn key_down(key: Key) -> Event {
    Event::Key {
        key,
        mods: Mods::NONE,
        down: true,
    }
}

#[test]
fn pending_events_survive_resize_and_render_until_taken() {
    let mut ids = NodeIdMap::new();
    let list_id = ids.id_for_key(A11yKey::widget("list"));
    let list = CompositeList::new(list_id, "Signers", vec![(1, "Alpha"), (2, "Beta")]);
    let mut app = App::with_id_map(Box::new(list), Theme::light(), ids);
    app.resize(Size::new(240.0, 120.0), 1.0);
    app.handle(key_down(Key::Tab));
    let _ = app.take_a11y_events();

    app.handle(key_down(Key::Char('d')));
    app.resize(Size::new(300.0, 140.0), 1.0);
    let _ = app.render();
    let events = app.a11y_snapshot().events;
    assert!(
        events.iter().any(|e| matches!(e, A11yEvent::Destroyed(_))),
        "resize and render must not drop pending Destroyed event"
    );
    let drained = app.take_a11y_events();
    assert_eq!(drained, events);
    assert!(app.a11y_snapshot().events.is_empty());
}

#[test]
fn with_title_and_set_title_advance_revision_and_emit_name_changed() {
    let mut ids = NodeIdMap::new();
    let b1 = ids.id_for_key(A11yKey::widget("b1"));
    let app = App::with_id_map(
        Box::new(TestButton::new(
            b1,
            "Go",
            Size::new(80.0, 32.0),
            Rc::new(RefCell::new(0)),
        )),
        Theme::light(),
        ids,
    );
    let s1 = app.a11y_snapshot();
    let mut app = app.with_title("Household");
    let s2 = app.a11y_snapshot();
    assert_eq!(s2.revision, s1.revision + 1);
    assert_eq!(s2.node(s2.root).unwrap().name, "Household");
    assert!(s2.events.contains(&A11yEvent::NameChanged(s2.root)));

    let _ = app.take_a11y_events();
    app.set_title("Household");
    assert_eq!(app.a11y_snapshot().revision, s2.revision);
    assert!(app.a11y_snapshot().events.is_empty());

    app.set_title("Signet");
    let s3 = app.a11y_snapshot();
    assert_eq!(s3.revision, s2.revision + 1);
    assert_eq!(s3.events, vec![A11yEvent::NameChanged(s3.root)]);
}

#[test]
fn clearing_focus_emits_focus_and_state_notifications() {
    let mut ids = NodeIdMap::new();
    let b1 = ids.id_for_key(A11yKey::widget("b1"));
    let mut app = App::with_id_map(
        Box::new(TestButton::new(
            b1,
            "Go",
            Size::new(80.0, 32.0),
            Rc::new(RefCell::new(0)),
        )),
        Theme::light(),
        ids,
    );
    app.resize(Size::new(200.0, 80.0), 1.0);
    assert!(app.set_focus(Some(b1)));
    let _ = app.take_a11y_events();
    assert!(app.set_focus(None));
    let snap = app.a11y_snapshot();
    assert_eq!(snap.focus, None);
    assert!(snap.events.contains(&A11yEvent::StateChanged(b1)));
    assert!(snap.events.contains(&A11yEvent::FocusChanged(snap.root)));
}

#[test]
fn reparenting_a_surviving_node_emits_reordered_on_both_parents() {
    let mut ids = NodeIdMap::new();
    let (a_id, b_id, child_id) = (
        ids.id_for_key(A11yKey::widget("box-a")),
        ids.id_for_key(A11yKey::widget("box-b")),
        ids.id_for_key(A11yKey::widget("child")),
    );
    let mut app = App::with_id_map(
        Box::new(ReparentWidget {
            id: NodeId::next(),
            a_id,
            b_id,
            child_id,
            in_b: false,
            size: Size::ZERO,
        }),
        Theme::light(),
        ids,
    );
    app.resize(Size::new(200.0, 120.0), 1.0);
    let _ = app.take_a11y_events();
    app.handle(key_down(Key::Char('m')));
    let snap = app.a11y_snapshot();
    assert!(snap.events.contains(&A11yEvent::Reordered(a_id)));
    assert!(snap.events.contains(&A11yEvent::Reordered(b_id)));
    assert!(!snap
        .events
        .iter()
        .any(|e| matches!(e, A11yEvent::Created(_) | A11yEvent::Destroyed(_))));
}

#[test]
fn active_descendant_events_track_focused_composite_only() {
    let mut ids = NodeIdMap::new();
    let (btn_id, list_a, list_b) = (
        ids.id_for_key(A11yKey::widget("btn")),
        ids.id_for_key(A11yKey::widget("list-a")),
        ids.id_for_key(A11yKey::widget("list-b")),
    );
    let bg_active = Rc::new(RefCell::new(0));
    let col = Column::new()
        .push(TestButton::new(
            btn_id,
            "Btn",
            Size::new(80.0, 32.0),
            Rc::new(RefCell::new(0)),
        ))
        .push(CompositeList::new(list_a, "Signers", vec![(1, "One")]))
        .push(BackgroundComposite {
            id: list_b,
            active_idx: bg_active.clone(),
        });
    let mut app = App::with_id_map(Box::new(col), Theme::light(), ids);
    app.resize(Size::new(240.0, 180.0), 1.0);
    app.handle(key_down(Key::Tab));
    let _ = app.take_a11y_events();

    *bg_active.borrow_mut() = 1;
    app.handle(Event::MouseMove {
        at: Point::new(1.0, 1.0),
        mods: Mods::NONE,
    });
    assert!(
        !app.a11y_snapshot()
            .events
            .iter()
            .any(|e| matches!(e, A11yEvent::ActiveDescendantChanged { .. })),
        "unfocused composite must not emit ActiveDescendantChanged"
    );

    let _ = app.take_a11y_events();
    app.handle(key_down(Key::Tab));
    assert_eq!(app.focus(), Some(list_a));
    assert!(app.a11y_snapshot().events.iter().any(|e| matches!(
        e,
        A11yEvent::ActiveDescendantChanged { container, active: Some(_) } if *container == list_a
    )));

    let _ = app.take_a11y_events();
    app.handle(key_down(Key::Tab));
    assert_eq!(app.focus(), Some(list_b));
    assert!(app.a11y_snapshot().events.iter().any(|e| matches!(
        e,
        A11yEvent::ActiveDescendantChanged { container, active: Some(_) } if *container == list_b
    )));
}

#[test]
fn cancelled_ime_preedit_does_not_emit_composition_committed() {
    let mut ids = NodeIdMap::new();
    let field_id = ids.id_for_key(A11yKey::widget("ime"));
    let mut app = App::with_id_map(
        Box::new(ImeCancelField {
            id: field_id,
            text: "hi".into(),
            marked: None,
        }),
        Theme::light(),
        ids,
    );
    app.resize(Size::new(200.0, 80.0), 1.0);
    app.handle(key_down(Key::Tab));
    app.handle(Event::ImePreedit {
        text: "ni".into(),
        caret: 2,
    });
    let _ = app.take_a11y_events();
    app.handle(key_down(Key::Escape));
    assert!(
        !app.a11y_snapshot()
            .events
            .iter()
            .any(|e| matches!(e, A11yEvent::CompositionCommitted { .. })),
        "cancelled preedit must not emit CompositionCommitted"
    );
}

#[test]
fn combo_expand_deduplicates_explicit_events_and_nan_noop_keeps_revision() {
    let mut ids = NodeIdMap::new();
    let id = ids.id_for_key(A11yKey::widget("combo"));
    let mut app = App::with_id_map(
        Box::new(ComboAndNanWidget {
            id,
            expanded: false,
            val: 0,
            extra_child: false,
            nan_range: false,
        }),
        Theme::light(),
        ids,
    );
    app.resize(Size::new(200.0, 80.0), 1.0);
    app.handle(key_down(Key::Tab));
    let _ = app.take_a11y_events();
    app.handle(key_down(Key::Char('e')));
    let events = app.a11y_snapshot().events;
    assert!(events.contains(&A11yEvent::StateChanged(id)));
    assert!(events.iter().any(|e| matches!(e, A11yEvent::Created(_))));
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, A11yEvent::RowExpanded(_))),
        "ComboBox must not emit RowExpanded"
    );
    let val_count = events
        .iter()
        .filter(|e| matches!(e, A11yEvent::ValueChanged(n) if *n == id))
        .count();
    assert_eq!(val_count, 1, "explicit ValueChanged must not duplicate");

    let mut ids2 = NodeIdMap::new();
    let id2 = ids2.id_for_key(A11yKey::widget("nan"));
    let mut app2 = App::with_id_map(
        Box::new(ComboAndNanWidget {
            id: id2,
            expanded: false,
            val: 0,
            extra_child: false,
            nan_range: true,
        }),
        Theme::light(),
        ids2,
    );
    app2.resize(Size::new(200.0, 80.0), 1.0);
    let rev = app2.a11y_snapshot().revision;
    app2.handle(Event::MouseMove {
        at: Point::new(1.0, 1.0),
        mods: Mods::NONE,
    });
    assert_eq!(app2.a11y_snapshot().revision, rev);
}
