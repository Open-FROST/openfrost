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

fn button_app(key: &str) -> (App, NodeId) {
    let mut ids = NodeIdMap::new();
    let b1 = ids.id_for_key(A11yKey::widget(key));
    let btn = TestButton::new(b1, "Go", Size::new(80.0, 32.0), Rc::new(RefCell::new(0)));
    (App::with_id_map(Box::new(btn), Theme::light(), ids), b1)
}

#[test]
fn with_title_and_set_title_advance_revision_and_emit_name_changed() {
    let (app, _) = button_app("b1");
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
    let (mut app, b1) = button_app("b1");
    app.resize(Size::new(200.0, 80.0), 1.0);
    assert!(app.set_focus(Some(b1)).0);
    let _ = app.take_a11y_events();
    assert!(app.set_focus(None).0);
    let snap = app.a11y_snapshot();
    assert_eq!(snap.focus, None);
    assert!(snap.events.contains(&A11yEvent::StateChanged(b1)));
    assert!(snap.events.contains(&A11yEvent::FocusChanged(snap.root)));
}

#[test]
fn reparenting_a_surviving_node_emits_reordered_on_both_parents() {
    let mut ids = NodeIdMap::new();
    let a_id = ids.id_for_key(A11yKey::widget("box-a"));
    let b_id = ids.id_for_key(A11yKey::widget("box-b"));
    let child_id = ids.id_for_key(A11yKey::widget("child"));
    let widget = ReparentWidget {
        id: NodeId::next(),
        a_id,
        b_id,
        child_id,
        in_b: false,
        size: Size::ZERO,
    };
    let mut app = App::with_id_map(Box::new(widget), Theme::light(), ids);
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

fn composite_focus_app() -> (App, NodeId, NodeId, Rc<RefCell<usize>>) {
    let mut ids = NodeIdMap::new();
    let btn_id = ids.id_for_key(A11yKey::widget("btn"));
    let list_a = ids.id_for_key(A11yKey::widget("list-a"));
    let list_b = ids.id_for_key(A11yKey::widget("list-b"));
    let bg_active = Rc::new(RefCell::new(0));
    let btn = TestButton::new(
        btn_id,
        "Btn",
        Size::new(80.0, 32.0),
        Rc::new(RefCell::new(0)),
    );
    let col = Column::new()
        .push(btn)
        .push(CompositeList::new(list_a, "Signers", vec![(1, "One")]))
        .push(BackgroundComposite {
            id: list_b,
            active_idx: bg_active.clone(),
        });
    let mut app = App::with_id_map(Box::new(col), Theme::light(), ids);
    app.resize(Size::new(240.0, 180.0), 1.0);
    (app, list_a, list_b, bg_active)
}

fn has_active_desc_event(app: &App, target: NodeId) -> bool {
    app.a11y_snapshot().events.iter().any(|e| {
        matches!(
            e,
            A11yEvent::ActiveDescendantChanged { container, active: Some(_) } if *container == target
        )
    })
}

#[test]
fn active_descendant_events_track_focused_composite_only() {
    let (mut app, list_a, list_b, bg_active) = composite_focus_app();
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
    assert!(has_active_desc_event(&app, list_a));

    let _ = app.take_a11y_events();
    app.handle(key_down(Key::Tab));
    assert_eq!(app.focus(), Some(list_b));
    assert!(has_active_desc_event(&app, list_b));
}

#[test]
fn cancelled_ime_preedit_does_not_emit_composition_committed() {
    let field_id = NodeId::next();
    for field in [
        ImeCancelField::appending(field_id, "hi"),
        ImeCancelField::replacing(field_id, "cat"),
    ] {
        let mut app = App::new(Box::new(field), Theme::light());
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
}

fn combo_app(key: &str, nan_range: bool) -> (App, NodeId) {
    let mut ids = NodeIdMap::new();
    let id = ids.id_for_key(A11yKey::widget(key));
    let widget = ComboAndNanWidget {
        id,
        expanded: false,
        val: 0,
        extra_child: false,
        nan_range,
    };
    let mut app = App::with_id_map(Box::new(widget), Theme::light(), ids);
    app.resize(Size::new(200.0, 80.0), 1.0);
    (app, id)
}

#[test]
fn combo_expand_deduplicates_explicit_events_and_nan_noop_keeps_revision() {
    let (mut app, id) = combo_app("combo", false);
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

    let (mut app2, _) = combo_app("nan", true);
    let rev = app2.a11y_snapshot().revision;
    app2.handle(Event::MouseMove {
        at: Point::new(1.0, 1.0),
        mods: Mods::NONE,
    });
    assert_eq!(app2.a11y_snapshot().revision, rev);
}
