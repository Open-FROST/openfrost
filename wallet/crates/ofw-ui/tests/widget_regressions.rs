use std::cell::{Cell, RefCell};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::rc::Rc;

use ofw_ui::{
    A11yAction, A11yKey, A11yResult, A11yValue, App, AppEffect, Button, Column, Event, Handled,
    Key, Label, MenuEntry, MenuSpec, Mods, MouseButton, NodeId, NodeIdMap, Point, Size, TextField,
    Theme, Widget,
};

fn field_app(field: TextField, id: NodeId, ids: NodeIdMap) -> App {
    let mut app = App::with_id_map(Box::new(field), Theme::light(), ids);
    app.resize(Size::new(260.0, 60.0), 1.0);
    let _ = app.set_focus(Some(id));
    app
}

fn root_field(app: &App) -> &TextField {
    (app.root() as &dyn std::any::Any)
        .downcast_ref::<TextField>()
        .expect("root is TextField")
}

fn left_click(x: f32, y: f32) -> Event {
    Event::MouseDown {
        at: Point::new(x, y),
        button: MouseButton::Left,
        mods: Mods::default(),
        clicks: 1,
    }
}

fn key_down(key: Key, mods: Mods) -> Event {
    Event::Key {
        key,
        mods,
        down: true,
    }
}

#[test]
fn ime_replace_uses_composed_preedit_coordinates() {
    let changes = Rc::new(Cell::new(0usize));
    let mut ids = NodeIdMap::new();
    let id = ids.id_for_key(A11yKey::widget("composed"));
    let c = changes.clone();
    let field = TextField::new()
        .with_id(id)
        .with_value("hllo")
        .on_change(move |_| c.set(c.get() + 1));
    let mut app = field_app(field, id, ids);
    let _ = app.perform_a11y(id, A11yAction::SetCaret(1), None);
    let _ = app.handle(Event::ImePreedit {
        text: "é".into(),
        caret: 1,
    });
    let _ = app.handle(Event::ImeReplace {
        range: (1, 2),
        text: "é".into(),
    });
    assert_eq!(root_field(&app).value(), "héllo");
    assert!(changes.get() >= 1);
}

#[test]
fn a11y_actions_validate_and_apply_in_composed_preedit_coordinates() {
    let mut ids = NodeIdMap::new();
    let id = ids.id_for_key(A11yKey::widget("a11y-composed"));
    let mut app = field_app(TextField::new().with_id(id).with_value("hllo"), id, ids);
    let _ = app.perform_a11y(id, A11yAction::SetCaret(1), None);
    let _ = app.handle(Event::ImePreedit {
        text: "é".into(),
        caret: 1,
    });
    let bad = A11yAction::InsertText {
        at: 99,
        text: "x".into(),
    };
    assert_eq!(app.perform_a11y(id, bad, None).0, A11yResult::Rejected);
    let marked = app.a11y_snapshot().node(id).unwrap().text.clone().unwrap();
    assert_eq!(marked.marked_range, Some((1, 2)));
    let rep = A11yAction::ReplaceText {
        range: (1, 2),
        text: "ê".into(),
    };
    assert_eq!(app.perform_a11y(id, rep, None).0, A11yResult::Handled);
    assert_eq!(root_field(&app).value(), "hêllo");
}

#[test]
fn mouse_click_materializes_preedit_and_copy_cut_ignore_active_preedit() {
    let mut ids = NodeIdMap::new();
    let id = ids.id_for_key(A11yKey::widget("preedit-ops"));
    let mut app = field_app(TextField::new().with_id(id).with_value("hello"), id, ids);
    let _ = app.perform_a11y(id, A11yAction::SetSelection(0, 5), None);
    let _ = app.handle(Event::ImePreedit {
        text: "abc".into(),
        caret: 3,
    });
    let cmd = Mods {
        cmd: true,
        ..Mods::default()
    };
    for ch in ['c', 'x'] {
        let (h, fx) = app.handle_event(key_down(Key::Char(ch), cmd));
        assert_eq!(h, Handled::Yes);
        assert!(!fx.iter().any(|e| matches!(e, AppEffect::Clipboard(_))));
    }
    let _ = app.handle(left_click(200.0, 18.0));
    assert_eq!(root_field(&app).value(), "abc");
    assert_eq!(root_field(&app).caret(), 3);
}

#[test]
fn text_field_default_cap_and_hard_limit_bound_inserts() {
    let mut ids = NodeIdMap::new();
    let id = ids.id_for_key(A11yKey::widget("cap-default"));
    let mut app = field_app(TextField::new().with_id(id), id, ids);
    let _ = app.handle(Event::Paste("a".repeat(5_000)));
    assert_eq!(root_field(&app).value().chars().count(), 4_096);

    let mut ids2 = NodeIdMap::new();
    let id2 = ids2.id_for_key(A11yKey::widget("cap-hard"));
    let f2 = TextField::new().with_id(id2).max_chars(usize::MAX);
    let mut app2 = field_app(f2, id2, ids2);
    let big = Some(A11yValue::Text("b".repeat(70_000).into()));
    let _ = app2.perform_a11y(id2, A11yAction::SetText, big);
    assert_eq!(root_field(&app2).value().chars().count(), 65_536);
}

fn live_action_button(
    btn_id: NodeId,
    saw_focus: Rc<Cell<bool>>,
    saw_origin: Rc<RefCell<Point>>,
) -> Button {
    Button::new("Open").with_id(btn_id).on_press(move |b, cx| {
        saw_focus.set(cx.is_focused(b, b.id()));
        *saw_origin.borrow_mut() = cx.origin();
        let next = cx.id_for_key(A11yKey::widget("next-field"));
        cx.request_focus(b, Some(next));
        let item = MenuEntry::Item {
            id: 1,
            title: "Item A".into(),
            key: None,
            enabled: true,
        };
        cx.show_menu(b, MenuSpec { items: vec![item] }, Point::new(4.0, 6.0));
    })
}

#[test]
fn button_perform_a11y_runs_with_live_event_cx() {
    let (saw_focus, saw_origin) = (
        Rc::new(Cell::new(false)),
        Rc::new(RefCell::new(Point::ZERO)),
    );
    let mut ids = NodeIdMap::new();
    let btn_id = ids.id_for_key(A11yKey::widget("act-btn"));
    let next_id = ids.id_for_key(A11yKey::widget("next-field"));
    let btn = live_action_button(btn_id, saw_focus.clone(), saw_origin.clone());
    let root = Column::new()
        .push(Label::new("Heading"))
        .push(btn)
        .push(TextField::new().with_id(next_id));
    let mut app = App::with_id_map(Box::new(root), Theme::light(), ids);
    app.resize(Size::new(300.0, 160.0), 1.0);
    let _ = app.set_focus(Some(btn_id));
    let expected = app.a11y_snapshot().node(btn_id).unwrap().bounds.origin();
    let (res, fx) = app.perform_a11y(btn_id, A11yAction::Press, None);
    assert_eq!(res, A11yResult::Handled);
    assert!(saw_focus.get() && *saw_origin.borrow() == expected);
    assert_eq!(app.focus(), Some(next_id));
    let menu_at = fx.iter().find_map(|e| match e {
        AppEffect::ShowMenu { at, .. } => Some(*at),
        _ => None,
    });
    assert_eq!(menu_at, Some(expected.offset(4.0, 6.0)));
}

#[test]
fn button_a11y_panic_restores_id_map_and_scope() {
    let mut ids = NodeIdMap::new();
    let btn_id = ids.id_for_key(A11yKey::widget("panic-btn"));
    let btn = Button::new("Boom").with_id(btn_id).on_press(|_, cx| {
        let _ = cx.id_for_key(A11yKey::widget("saved-before-panic"));
        panic!("callback failure");
    });
    let mut app = App::with_id_map(Box::new(btn), Theme::light(), ids);
    let caught = catch_unwind(AssertUnwindSafe(|| {
        let _ = app.perform_a11y(btn_id, A11yAction::Press, None);
    }));
    assert!(caught.is_err());
    app.republish();
    assert_eq!(app.id_for_key(A11yKey::widget("panic-btn")), btn_id);
}

#[test]
fn button_clears_pressed_paint_when_capture_is_cancelled() {
    let mut ids = NodeIdMap::new();
    let b1 = ids.id_for_key(A11yKey::widget("b1"));
    let b2 = ids.id_for_key(A11yKey::widget("b2"));
    let root = Column::new()
        .push(Button::new("First").with_id(b1))
        .push(Button::new("Second").with_id(b2));
    let mut app = App::with_id_map(Box::new(root), Theme::light(), ids);
    app.resize(Size::new(220.0, 120.0), 1.0);
    let r = app.a11y_snapshot().node(b1).unwrap().bounds;
    let (px, py) = ((r.x + 6.0) as u32, (r.y + 6.0) as u32);
    let _ = app.handle(left_click(r.x + 12.0, r.y + 12.0));
    assert_eq!(app.render().pixel(px, py), 0xFF8D_D4DA);

    let _ = app.handle(key_down(Key::Tab, Mods::default()));
    assert_eq!(app.render().pixel(px, py), 0xFFFF_FFFF);

    let _ = app.handle(left_click(r.x + 12.0, r.y + 12.0));
    app.republish();
    assert_eq!(app.render().pixel(px, py), 0xFFFF_FFFF);
}

#[test]
fn combining_mark_hit_offset_never_splits_base_and_mark() {
    let mut ids = NodeIdMap::new();
    let id = ids.id_for_key(A11yKey::widget("comb"));
    let field = TextField::new().with_id(id).with_value("e\u{0301}x");
    let mut app = field_app(field, id, ids);
    let snap = app.a11y_snapshot();
    let e_box = snap.node(id).unwrap().text.as_ref().unwrap().char_bounds[0];
    let _ = app.handle(left_click(e_box.x + e_box.w * 0.75, 18.0));
    assert_eq!(root_field(&app).caret(), 2);
    let _ = app.handle(left_click(e_box.x + e_box.w * 0.25, 18.0));
    assert_eq!(root_field(&app).caret(), 0);
}

fn field_and_button(value: &str) -> (App, NodeId, NodeId) {
    let mut ids = NodeIdMap::new();
    let f_id = ids.id_for_key(A11yKey::widget("tf-pre"));
    let b_id = ids.id_for_key(A11yKey::widget("btn-pre"));
    let root = Column::new()
        .push(TextField::new().with_id(f_id).with_value(value))
        .push(Button::new("Next").with_id(b_id));
    let mut app = App::with_id_map(Box::new(root), Theme::light(), ids);
    app.resize(Size::new(260.0, 120.0), 1.0);
    (app, f_id, b_id)
}

#[test]
fn tab_clears_active_preedit_and_unfocused_field_hides_underline() {
    let (mut app, f_id, b_id) = field_and_button("ok");
    let _ = app.set_focus(Some(f_id));
    let pre = Event::ImePreedit {
        text: "ni".into(),
        caret: 2,
    };
    let _ = app.handle(pre.clone());
    let _ = app.handle(key_down(Key::Tab, Mods::default()));
    assert_eq!(app.focus(), Some(b_id));
    let snap = app.a11y_snapshot();
    let info = snap.node(f_id).unwrap().text.as_ref().unwrap();
    assert_eq!((info.marked_range, info.value.as_str()), (None, "ok"));

    let _ = app.set_focus(Some(f_id));
    let _ = app.handle(pre);
    let _ = app.set_focus(Some(b_id));
    let (mut plain, _, b2) = field_and_button("okni");
    let _ = plain.set_focus(Some(b2));
    assert_eq!(app.render().pixels(), plain.render().pixels());
}
