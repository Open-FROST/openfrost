mod common;

use std::cell::RefCell;
use std::rc::Rc;

use common::{CompositeList, TestBox, TestButton, TestField};
use ofw_ui::{
    A11yAction, A11yEvent, A11yKey, A11yResult, A11yValue, App, AppEffect, Column, Event, Key,
    Mods, NodeId, NodeIdMap, Padding, Point, Role, Size, Theme,
};

fn key_down(key: Key) -> Event {
    Event::Key {
        key,
        mods: Mods::NONE,
        down: true,
    }
}

fn build_golden_app() -> (App, NodeId, NodeId) {
    let mut ids = NodeIdMap::new();
    let _win = ids.id_for_key(A11yKey::widget("window"));
    let main_id = ids.id_for_key(A11yKey::widget("main"));
    let b1 = ids.id_for_key(A11yKey::widget("sign"));
    let b2 = ids.id_for_key(A11yKey::widget("cancel"));
    let field = ids.id_for_key(A11yKey::widget("memo"));
    let deco = ids.id_for_key(A11yKey::widget("spacer"));
    let presses = Rc::new(RefCell::new(0));
    let root = Column::new()
        .with_id(main_id)
        .with_a11y(Role::Main, "Workspace")
        .padding(Padding::all(12.0))
        .gap(8.0)
        .push(TestButton::new(
            b1,
            "Sign",
            Size::new(120.0, 32.0),
            presses.clone(),
        ))
        .push(TestBox::decoration(deco, Size::new(10.0, 4.0)))
        .push(TestButton::new(
            b2,
            "Cancel",
            Size::new(120.0, 32.0),
            presses,
        ))
        .push(TestField::new(field, "Memo", Size::new(200.0, 32.0)));
    let mut app = App::with_id_map(Box::new(root), Theme::light(), ids).with_title("Wallet");
    app.resize(Size::new(320.0, 200.0), 1.0);
    app.handle(key_down(Key::Tab));
    (app, b1, deco)
}

#[test]
fn golden_basic_snapshot_matches_fixture() {
    let (app, b1, deco) = build_golden_app();
    let snap = app.a11y_snapshot();
    snap.validate().expect("golden tree must be valid");
    assert_eq!(snap.focus, Some(b1));
    assert!(snap.node(deco).is_none());
    assert!(snap.dump().contains("Button \"Sign\""));

    let actual = snap.to_json();
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/trees/basic.json");
    if std::env::var("UPDATE_TREES").as_deref() == Ok("1") {
        std::fs::create_dir_all(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/trees")).unwrap();
        std::fs::write(path, &actual).unwrap();
    }
    let expected = std::fs::read_to_string(path).expect("missing tests/trees/basic.json");
    assert_eq!(actual, expected);
}

#[test]
fn revision_increments_on_semantic_changes_and_holds_steady_on_noop() {
    let mut ids = NodeIdMap::new();
    let list_id = ids.id_for_key(A11yKey::widget("list"));
    let list = CompositeList::new(list_id, "Signers", vec![(1, "Alpha"), (2, "Beta")]);
    let mut app = App::with_id_map(Box::new(list), Theme::light(), ids);
    app.resize(Size::new(240.0, 120.0), 1.0);
    let s1 = app.a11y_snapshot();
    app.handle(Event::MouseMove {
        at: Point::new(5.0, 5.0),
        mods: Mods::NONE,
    });
    assert_eq!(app.a11y_snapshot().revision, s1.revision);

    app.handle(key_down(Key::Tab));
    let s2 = app.a11y_snapshot();
    assert_eq!(s2.revision, s1.revision + 1);
    assert!(s2.events.contains(&A11yEvent::FocusChanged(list_id)));

    app.handle(key_down(Key::Down));
    assert!(app.a11y_snapshot().events.iter().any(|e| matches!(
        e,
        A11yEvent::ActiveDescendantChanged { container, .. } if *container == list_id
    )));
    assert_list_mutations(&mut app, list_id);
}

fn assert_list_mutations(app: &mut App, list_id: NodeId) {
    let _ = app.take_a11y_events();
    app.handle(key_down(Key::Space));
    assert!(app
        .take_a11y_events()
        .iter()
        .any(|e| matches!(e, A11yEvent::SelectionChanged(_))));
    app.handle(key_down(Key::Right));
    assert!(app
        .take_a11y_events()
        .iter()
        .any(|e| matches!(e, A11yEvent::RowExpanded(_))));
    app.handle(key_down(Key::Left));
    assert!(app
        .take_a11y_events()
        .iter()
        .any(|e| matches!(e, A11yEvent::RowCollapsed(_))));
    app.handle(key_down(Key::Char('n')));
    assert!(app
        .take_a11y_events()
        .iter()
        .any(|e| matches!(e, A11yEvent::NameChanged(_))));
    app.handle(key_down(Key::Char('r')));
    assert!(app
        .take_a11y_events()
        .iter()
        .any(|e| matches!(e, A11yEvent::Reordered(id) if *id == list_id)));
    app.handle(key_down(Key::Char('d')));
    assert!(app
        .take_a11y_events()
        .iter()
        .any(|e| matches!(e, A11yEvent::Destroyed(_))));
}

#[test]
fn perform_a11y_dispatches_press_focus_and_rejects_disabled() {
    let mut ids = NodeIdMap::new();
    let (btn, dis, ro) = (
        ids.id_for_key(A11yKey::widget("btn")),
        ids.id_for_key(A11yKey::widget("dis")),
        ids.id_for_key(A11yKey::widget("ro")),
    );
    let presses = Rc::new(RefCell::new(0));
    let col = Column::new()
        .push(TestButton::new(
            btn,
            "Send",
            Size::new(100.0, 32.0),
            presses.clone(),
        ))
        .push(TestButton::new(dis, "Locked", Size::new(100.0, 32.0), presses.clone()).disabled())
        .push(TestField::new(ro, "Address", Size::new(160.0, 32.0)).read_only("bc1qtest"));
    let mut app = App::with_id_map(Box::new(col), Theme::light(), ids);
    app.resize(Size::new(240.0, 160.0), 1.0);

    let (res, fx) = app.perform_a11y(btn, A11yAction::Press, None);
    assert_eq!(
        (res, *presses.borrow(), fx.contains(&AppEffect::Redraw)),
        (A11yResult::Handled, 1, true)
    );
    assert_eq!(
        app.perform_a11y(dis, A11yAction::Press, None).0,
        A11yResult::Rejected
    );
    assert_eq!(
        app.perform_a11y(btn, A11yAction::SetCaret(0), None).0,
        A11yResult::Unsupported
    );
    assert_eq!(
        app.perform_a11y(ro, A11yAction::SetSelection(0, 4), None).0,
        A11yResult::Handled
    );
    assert_eq!(
        app.perform_a11y(ro, A11yAction::SetText, Some(A11yValue::Text("x".into())))
            .0,
        A11yResult::Rejected
    );
}

#[test]
fn perform_a11y_edits_text_and_emits_ime_composition_events() {
    let mut ids = NodeIdMap::new();
    let field = ids.id_for_key(A11yKey::widget("field"));
    let mut app = App::with_id_map(
        Box::new(TestField::new(field, "Label", Size::new(160.0, 32.0))),
        Theme::light(),
        ids,
    );
    app.resize(Size::new(240.0, 80.0), 1.0);
    assert_eq!(
        app.perform_a11y(field, A11yAction::Focus, None).0,
        A11yResult::Handled
    );
    assert_eq!(app.focus(), Some(field));
    assert_eq!(app.a11y_snapshot().focus, Some(field));
    assert_eq!(
        app.perform_a11y(
            field,
            A11yAction::SetText,
            Some(A11yValue::Text("₿10".into()))
        )
        .0,
        A11yResult::Handled
    );
    assert!(app.a11y_snapshot().events.iter().any(|e| matches!(
        e,
        A11yEvent::TextChanged { id, range, inserted }
            if *id == field && *range == (0, 0) && inserted == "₿10"
    )));
    assert!(app.a11y_snapshot().events.iter().any(|e| matches!(
        e,
        A11yEvent::CaretChanged { id, caret } if *id == field && *caret == 3
    )));
    assert!(app
        .a11y_snapshot()
        .events
        .contains(&A11yEvent::ValueChanged(field)));
    assert_eq!(
        app.perform_a11y(
            field,
            A11yAction::InsertText {
                at: 1,
                text: "2".into()
            },
            None
        )
        .0,
        A11yResult::Handled
    );
    assert!(app.a11y_snapshot().events.iter().any(|e| matches!(
        e,
        A11yEvent::TextChanged { id, range, inserted }
            if *id == field && *range == (1, 1) && inserted == "2"
    )));
    assert_eq!(
        app.perform_a11y(
            field,
            A11yAction::ReplaceText {
                range: (1, 3),
                text: "5".into()
            },
            None
        )
        .0,
        A11yResult::Handled
    );
    assert!(app.a11y_snapshot().events.iter().any(|e| matches!(
        e,
        A11yEvent::TextChanged { id, range, inserted }
            if *id == field && *range == (1, 3) && inserted == "5"
    )));
    assert_eq!(
        app.perform_a11y(field, A11yAction::DeleteText { range: (1, 2) }, None)
            .0,
        A11yResult::Handled
    );
    assert!(app.a11y_snapshot().events.iter().any(|e| matches!(
        e,
        A11yEvent::TextChanged { id, range, inserted }
            if *id == field && *range == (1, 2) && inserted.is_empty()
    )));
    assert_eq!(
        app.a11y_snapshot()
            .node(field)
            .unwrap()
            .text
            .as_ref()
            .unwrap()
            .value,
        "₿0"
    );
    assert_eq!(
        app.perform_a11y(field, A11yAction::SetSelection(0, 2), None)
            .0,
        A11yResult::Handled
    );
    assert!(app.a11y_snapshot().events.iter().any(|e| matches!(
        e,
        A11yEvent::SelectionTextChanged { id, selection }
            if *id == field && *selection == (0, 2)
    )));
    app.handle(Event::ImePreedit {
        text: "ni".into(),
        caret: 2,
    });
    assert!(app
        .a11y_snapshot()
        .events
        .iter()
        .any(|e| matches!(e, A11yEvent::CompositionUpdated { id, .. } if *id == field)));
    app.handle(Event::ImeCommit("你".into()));
    assert!(app.a11y_snapshot().events.iter().any(|e| matches!(
        e,
        A11yEvent::CompositionCommitted { id, text } if *id == field && text == "你"
    )));
}
