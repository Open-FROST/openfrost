mod common;

use std::cell::RefCell;
use std::rc::Rc;

use common::{
    EscHandler, GhostFocusable, MenuKeyWidget, ModalOverlay, NonFocusableClaimant,
    PermissiveDisabled, TestButton, TestField, UnlockButton,
};
use ofw_ui::{
    A11yAction, A11yKey, A11yResult, App, AppEffect, Column, Event, Key, MenuEntry, MenuSpec, Mods,
    NodeId, NodeIdMap, Padding, Point, Size, Theme,
};

fn key_down(key: Key) -> Event {
    Event::Key {
        key,
        mods: Mods::NONE,
        down: true,
    }
}

#[test]
fn escape_behind_modal_skips_inaccessible_background_handler() {
    let mut ids = NodeIdMap::new();
    let (bg_id, dlg_id, ok_id) = (
        ids.id_for_key(A11yKey::widget("bg-btn")),
        ids.id_for_key(A11yKey::widget("dialog")),
        ids.id_for_key(A11yKey::widget("ok-btn")),
    );
    let open = Rc::new(RefCell::new(true));
    let log = Rc::new(RefCell::new(Vec::new()));
    let p = Rc::new(RefCell::new(0));
    let bg = EscHandler::new(
        NodeId::next(),
        "bg-esc",
        true,
        log.clone(),
        TestButton::new(bg_id, "Background", Size::new(100.0, 32.0), p.clone()),
    );
    let overlay = ModalOverlay::new(
        NodeId::next(),
        dlg_id,
        open.clone(),
        bg,
        TestButton::new(ok_id, "Confirm", Size::new(100.0, 32.0), p),
    )
    .with_opener(bg_id);
    let mut app = App::with_id_map(Box::new(overlay), Theme::light(), ids);
    app.resize(Size::new(300.0, 200.0), 1.0);
    app.handle(key_down(Key::Escape));
    assert!(!*open.borrow(), "modal must close on Escape");
    assert!(log.borrow().is_empty(), "background handler must not run");
    assert_eq!(app.focus(), Some(bg_id));
}

#[test]
fn escape_reaches_sibling_overlay_when_another_button_holds_focus() {
    let mut ids = NodeIdMap::new();
    let (ok_id, menu_btn_id) = (
        ids.id_for_key(A11yKey::widget("ok")),
        ids.id_for_key(A11yKey::widget("menu-item")),
    );
    let log = Rc::new(RefCell::new(Vec::new()));
    let p = Rc::new(RefCell::new(0));
    let submenu = EscHandler::new(
        NodeId::next(),
        "submenu",
        true,
        log.clone(),
        TestButton::new(menu_btn_id, "Copy", Size::new(80.0, 28.0), p.clone()),
    );
    let inner = Column::new()
        .push(TestButton::new(ok_id, "OK", Size::new(80.0, 32.0), p))
        .push(submenu);
    let outer = EscHandler::new(NodeId::next(), "dialog", true, log.clone(), inner);
    let mut app = App::with_id_map(Box::new(outer), Theme::light(), ids);
    app.resize(Size::new(300.0, 200.0), 1.0);
    app.handle(key_down(Key::Tab));
    assert_eq!(app.focus(), Some(ok_id));
    app.handle(key_down(Key::Escape));
    assert_eq!(*log.borrow(), vec!["submenu"]);
}

#[test]
fn focused_keyboard_and_a11y_show_menu_use_window_origin() {
    let mut ids = NodeIdMap::new();
    let id = ids.id_for_key(A11yKey::widget("menu-key"));
    let col = Column::new()
        .padding(Padding::all(20.0))
        .push(MenuKeyWidget::new(id));
    let mut app = App::with_id_map(Box::new(col), Theme::light(), ids);
    app.resize(Size::new(200.0, 120.0), 1.0);
    app.handle(key_down(Key::Tab));
    let expected = AppEffect::ShowMenu {
        opener: Some(id),
        spec: MenuSpec {
            items: vec![MenuEntry::Separator],
        },
        at: Point::new(20.0, 20.0),
    };
    let fx = app.handle(key_down(Key::Menu));
    assert!(fx.contains(&expected));
    let (res, a11y_fx) = app.perform_a11y(id, A11yAction::ShowMenu, None);
    assert_eq!(res, A11yResult::Handled);
    assert!(a11y_fx.contains(&expected));
}

#[test]
fn focus_ring_at_window_edge_never_paints_inside_the_control() {
    let mut ids = NodeIdMap::new();
    let b1 = ids.id_for_key(A11yKey::widget("edge-btn"));
    let col = Column::new().push(TestButton::new(
        b1,
        "Edge",
        Size::new(80.0, 32.0),
        Rc::new(RefCell::new(0)),
    ));
    let mut app = App::with_id_map(Box::new(col), Theme::light(), ids);
    app.resize(Size::new(120.0, 80.0), 1.0);
    app.handle(key_down(Key::Tab));
    let canvas = app.render();
    let surface_alt = 0xFFF6_F8F9_u32;
    let navy = 0xFF10_2F3B_u32;
    let white = 0xFFFF_FFFF_u32;
    assert_eq!(canvas.pixel(0, 0), surface_alt);
    assert_eq!(canvas.pixel(2, 2), surface_alt);
    assert_eq!(canvas.pixel(80, 10), white);
    assert_eq!(canvas.pixel(81, 10), navy);
    assert_eq!(canvas.pixel(82, 10), navy);
}

#[test]
fn focusable_without_a11y_node_is_skipped_and_disabled_is_gated_by_toolkit() {
    let mut ids = NodeIdMap::new();
    let (ghost_id, dis_id, ok_id) = (
        ids.id_for_key(A11yKey::widget("ghost")),
        ids.id_for_key(A11yKey::widget("dis")),
        ids.id_for_key(A11yKey::widget("ok")),
    );
    let disabled = Rc::new(RefCell::new(true));
    let presses = Rc::new(RefCell::new(0));
    let col = Column::new()
        .push(GhostFocusable(ghost_id))
        .push(PermissiveDisabled {
            id: dis_id,
            disabled: disabled.clone(),
            presses: presses.clone(),
            size: Size::ZERO,
        })
        .push(TestButton::new(
            ok_id,
            "OK",
            Size::new(80.0, 32.0),
            Rc::new(RefCell::new(0)),
        ));
    let mut app = App::with_id_map(Box::new(col), Theme::light(), ids);
    app.resize(Size::new(200.0, 160.0), 1.0);

    let snap = app.a11y_snapshot();
    assert!(snap.node(dis_id).unwrap().actions.is_empty());
    assert_eq!(
        app.perform_a11y(dis_id, A11yAction::Press, None).0,
        A11yResult::Rejected
    );
    assert_eq!(*presses.borrow(), 0);

    app.handle(key_down(Key::Tab));
    assert_eq!(app.focus(), Some(ok_id));
    assert_eq!(app.a11y_snapshot().focus, Some(ok_id));
}

#[test]
fn perform_a11y_focus_rejects_non_focusable_and_focuses_non_root_field() {
    let mut ids = NodeIdMap::new();
    let (nf_id, btn_id, field_id) = (
        ids.id_for_key(A11yKey::widget("nf")),
        ids.id_for_key(A11yKey::widget("btn")),
        ids.id_for_key(A11yKey::widget("field")),
    );
    let col = Column::new()
        .push(NonFocusableClaimant(nf_id))
        .push(TestButton::new(
            btn_id,
            "First",
            Size::new(80.0, 32.0),
            Rc::new(RefCell::new(0)),
        ))
        .push(TestField::new(field_id, "Memo", Size::new(140.0, 32.0)));
    let mut app = App::with_id_map(Box::new(col), Theme::light(), ids);
    app.resize(Size::new(240.0, 160.0), 1.0);

    assert_eq!(
        app.perform_a11y(nf_id, A11yAction::Focus, None).0,
        A11yResult::Rejected
    );
    assert_eq!(app.focus(), None);

    assert_eq!(
        app.perform_a11y(field_id, A11yAction::Focus, None).0,
        A11yResult::Handled
    );
    assert_eq!(app.focus(), Some(field_id));
    assert_eq!(app.a11y_snapshot().focus, Some(field_id));
    app.handle(Event::Text("hi".into()));
    assert_eq!(
        app.a11y_snapshot()
            .node(field_id)
            .unwrap()
            .text
            .as_ref()
            .unwrap()
            .value,
        "hi"
    );
}

#[test]
fn unlock_then_focus_and_a11y_cancel_restore_focus() {
    let mut ids = NodeIdMap::new();
    let (unlock_id, target_id) = (
        ids.id_for_key(A11yKey::widget("unlock")),
        ids.id_for_key(A11yKey::widget("target")),
    );
    let disabled = Rc::new(RefCell::new(true));
    let col = Column::new()
        .push(UnlockButton {
            id: unlock_id,
            target_id,
            target_disabled: disabled.clone(),
            size: Size::ZERO,
        })
        .push(PermissiveDisabled {
            id: target_id,
            disabled,
            presses: Rc::new(RefCell::new(0)),
            size: Size::ZERO,
        });
    let mut app = App::with_id_map(Box::new(col), Theme::light(), ids);
    app.resize(Size::new(200.0, 120.0), 1.0);
    app.handle(key_down(Key::Tab));
    assert_eq!(app.focus(), Some(unlock_id));
    app.handle(key_down(Key::Enter));
    assert_eq!(app.focus(), Some(target_id));
    assert_eq!(app.a11y_snapshot().focus, Some(target_id));

    let mut ids2 = NodeIdMap::new();
    let (bg_id, dlg_id, ok_id) = (
        ids2.id_for_key(A11yKey::widget("bg")),
        ids2.id_for_key(A11yKey::widget("dlg")),
        ids2.id_for_key(A11yKey::widget("ok")),
    );
    let open = Rc::new(RefCell::new(true));
    let p = Rc::new(RefCell::new(0));
    let overlay = ModalOverlay::new(
        NodeId::next(),
        dlg_id,
        open,
        TestButton::new(bg_id, "Opener", Size::new(80.0, 32.0), p.clone()),
        TestButton::new(ok_id, "OK", Size::new(80.0, 32.0), p),
    )
    .with_opener(bg_id);
    let mut app2 = App::with_id_map(Box::new(overlay), Theme::light(), ids2);
    app2.resize(Size::new(240.0, 160.0), 1.0);
    app2.handle(key_down(Key::Tab));
    assert_eq!(app2.focus(), Some(ok_id));
    assert_eq!(
        app2.perform_a11y(dlg_id, A11yAction::Cancel, None).0,
        A11yResult::Handled
    );
    assert_eq!(app2.focus(), Some(bg_id));
    assert_eq!(app2.a11y_snapshot().focus, Some(bg_id));
}
