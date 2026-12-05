mod common;

use std::cell::RefCell;
use std::rc::Rc;

use common::{CompositeList, EscHandler, ModalOverlay, TestButton, TestField};
use ofw_ui::{
    A11yAction, A11yKey, A11yResult, App, Column, Event, Key, Mods, NodeId, NodeIdMap, Padding,
    Size, States, Theme,
};

fn key_down(key: Key, shift: bool) -> Event {
    Event::Key {
        key,
        mods: Mods {
            shift,
            ..Mods::NONE
        },
        down: true,
    }
}

fn key_up(key: Key) -> Event {
    Event::Key {
        key,
        mods: Mods::NONE,
        down: false,
    }
}

#[test]
fn tab_and_shift_tab_cycle_through_three_buttons_and_a_field() {
    let mut ids = NodeIdMap::new();
    let (b1, b2, b3, f1) = (
        ids.id_for_key(A11yKey::widget("btn-1")),
        ids.id_for_key(A11yKey::widget("btn-2")),
        ids.id_for_key(A11yKey::widget("btn-3")),
        ids.id_for_key(A11yKey::widget("field-1")),
    );
    let p = Rc::new(RefCell::new(0));
    let col = Column::new()
        .padding(Padding::all(8.0))
        .gap(8.0)
        .push(TestButton::new(
            b1,
            "One",
            Size::new(100.0, 32.0),
            p.clone(),
        ))
        .push(TestButton::new(
            b2,
            "Two",
            Size::new(100.0, 32.0),
            p.clone(),
        ))
        .push(TestButton::new(b3, "Three", Size::new(100.0, 32.0), p))
        .push(TestField::new(f1, "Memo", Size::new(180.0, 32.0)));
    let mut app = App::with_id_map(Box::new(col), Theme::light(), ids);
    app.resize(Size::new(300.0, 240.0), 1.0);
    assert_eq!(app.focus(), None);
    for expected in [b1, b2, b3, f1, b1] {
        app.handle(key_down(Key::Tab, false));
        assert_eq!(app.focus(), Some(expected));
    }
    for expected in [f1, b3, b2, b1, f1] {
        app.handle(key_down(Key::Tab, true));
        assert_eq!(app.focus(), Some(expected));
    }
}

#[test]
fn enter_and_space_on_a_focused_button_fire_press_once() {
    let mut ids = NodeIdMap::new();
    let (b1, b2) = (
        ids.id_for_key(A11yKey::widget("b1")),
        ids.id_for_key(A11yKey::widget("b2")),
    );
    let (p1, p2) = (Rc::new(RefCell::new(0)), Rc::new(RefCell::new(0)));
    let col = Column::new()
        .push(TestButton::new(
            b1,
            "First",
            Size::new(100.0, 32.0),
            p1.clone(),
        ))
        .push(TestButton::new(
            b2,
            "Second",
            Size::new(100.0, 32.0),
            p2.clone(),
        ));
    let mut app = App::with_id_map(Box::new(col), Theme::light(), ids);
    app.resize(Size::new(200.0, 120.0), 1.0);
    app.handle(key_down(Key::Tab, false));
    app.handle(key_down(Key::Enter, false));
    app.handle(key_up(Key::Enter));
    assert_eq!((*p1.borrow(), *p2.borrow()), (1, 0));
    app.handle(key_down(Key::Space, false));
    app.handle(key_up(Key::Space));
    assert_eq!((*p1.borrow(), *p2.borrow()), (2, 0));
}

#[test]
fn escape_reaches_the_innermost_handler_first_and_never_doubles() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let btn = TestButton::new(
        NodeId::next(),
        "Inside",
        Size::new(100.0, 32.0),
        Rc::new(RefCell::new(0)),
    );
    let inner = EscHandler::new(NodeId::next(), "inner", true, log.clone(), btn);
    let outer = EscHandler::new(NodeId::next(), "outer", true, log.clone(), inner);
    let mut app = App::new(Box::new(outer), Theme::light());
    app.resize(Size::new(200.0, 100.0), 1.0);
    app.handle(key_down(Key::Escape, false));
    app.handle(key_down(Key::Tab, false));
    app.handle(key_down(Key::Escape, false));
    assert_eq!(*log.borrow(), vec!["inner", "inner"]);

    let bubble_log = Rc::new(RefCell::new(Vec::new()));
    let btn2 = TestButton::new(
        NodeId::next(),
        "Inside",
        Size::new(100.0, 32.0),
        Rc::new(RefCell::new(0)),
    );
    let inner2 = EscHandler::new(NodeId::next(), "inner", false, bubble_log.clone(), btn2);
    let outer2 = EscHandler::new(NodeId::next(), "outer", false, bubble_log.clone(), inner2);
    let mut app2 = App::new(Box::new(outer2), Theme::light());
    app2.handle(key_down(Key::Tab, false));
    app2.handle(key_down(Key::Escape, false));
    assert_eq!(*bubble_log.borrow(), vec!["inner", "outer"]);
}

#[test]
fn disabled_buttons_are_skipped_by_tab() {
    let mut ids = NodeIdMap::new();
    let (b1, b2, b3) = (
        ids.id_for_key(A11yKey::widget("b1")),
        ids.id_for_key(A11yKey::widget("b2")),
        ids.id_for_key(A11yKey::widget("b3")),
    );
    let p = Rc::new(RefCell::new(0));
    let col = Column::new()
        .push(TestButton::new(
            b1,
            "Enabled A",
            Size::new(100.0, 32.0),
            p.clone(),
        ))
        .push(TestButton::new(b2, "Disabled", Size::new(100.0, 32.0), p.clone()).disabled())
        .push(TestButton::new(b3, "Enabled B", Size::new(100.0, 32.0), p));
    let mut app = App::with_id_map(Box::new(col), Theme::light(), ids);
    app.resize(Size::new(200.0, 160.0), 1.0);
    app.handle(key_down(Key::Tab, false));
    assert_eq!(app.focus(), Some(b1));
    app.handle(key_down(Key::Tab, false));
    assert_eq!(app.focus(), Some(b3));
}

#[test]
fn composite_widget_keeps_keyboard_focus_and_moves_active_descendant() {
    let mut ids = NodeIdMap::new();
    let list_id = ids.id_for_key(A11yKey::widget("signers"));
    let list = CompositeList::new(list_id, "Signers", vec![(10, "Pi One"), (20, "Pi Two")]);
    let mut app = App::with_id_map(Box::new(list), Theme::light(), ids);
    app.resize(Size::new(240.0, 120.0), 1.0);
    app.handle(key_down(Key::Tab, false));
    let s1 = app.a11y_snapshot();
    assert_eq!(s1.focus, Some(list_id));
    let first = s1.active_descendant.expect("first item active");
    app.handle(key_down(Key::Down, false));
    let s2 = app.a11y_snapshot();
    assert_eq!(s2.focus, Some(list_id));
    assert_ne!(Some(first), s2.active_descendant);
}

#[test]
fn modal_dialog_traps_focus_hides_background_and_restores_on_escape() {
    let mut ids = NodeIdMap::new();
    let (bg_id, dlg_id, ok_id) = (
        ids.id_for_key(A11yKey::widget("bg-btn")),
        ids.id_for_key(A11yKey::widget("dialog")),
        ids.id_for_key(A11yKey::widget("ok-btn")),
    );
    let open = Rc::new(RefCell::new(false));
    let p = Rc::new(RefCell::new(0));
    let overlay = ModalOverlay::new(
        NodeId::next(),
        dlg_id,
        open.clone(),
        TestButton::new(bg_id, "Background", Size::new(100.0, 32.0), p.clone()),
        TestButton::new(ok_id, "Confirm", Size::new(100.0, 32.0), p),
    )
    .with_opener(bg_id);
    let mut app = App::with_id_map(Box::new(overlay), Theme::light(), ids);
    app.resize(Size::new(300.0, 200.0), 1.0);
    app.handle(key_down(Key::Tab, false));
    assert_eq!(app.focus(), Some(bg_id));

    app.handle(key_down(Key::Char('o'), false));
    assert_eq!(app.focus(), Some(ok_id));
    let snap = app.a11y_snapshot();
    snap.validate().expect("modal snapshot valid");
    assert!(snap
        .node(bg_id)
        .unwrap()
        .states
        .contains(States::INACCESSIBLE));
    assert_eq!(
        app.perform_a11y(bg_id, A11yAction::Press, None).0,
        A11yResult::Rejected
    );
    app.handle(key_down(Key::Tab, false));
    assert_eq!(app.focus(), Some(ok_id));
    app.handle(key_down(Key::Escape, false));
    let closed = app.a11y_snapshot();
    assert!(!closed
        .node(bg_id)
        .unwrap()
        .states
        .contains(States::INACCESSIBLE));
    assert_eq!(app.focus(), Some(bg_id));
    assert_eq!(closed.focus, Some(bg_id));
}

#[test]
fn focus_ring_paints_a_two_point_navy_ring_at_1x_and_2x() {
    let mut ids = NodeIdMap::new();
    let b1 = ids.id_for_key(A11yKey::widget("btn-1"));
    let col = Column::new()
        .padding(Padding::all(12.0))
        .push(TestButton::new(
            b1,
            "Sign",
            Size::new(80.0, 32.0),
            Rc::new(RefCell::new(0)),
        ));
    let mut app = App::with_id_map(Box::new(col), Theme::light(), ids);
    app.resize(Size::new(140.0, 80.0), 1.0);
    app.handle(key_down(Key::Tab, false));

    let (navy, white) = (0xFF10_2F3B_u32, 0xFFFF_FFFF_u32);
    let c1 = app.render();
    assert_eq!(
        (
            c1.pixel(50, 9),
            c1.pixel(50, 10),
            c1.pixel(50, 11),
            c1.pixel(50, 8)
        ),
        (navy, navy, white, white)
    );

    app.resize(Size::new(140.0, 80.0), 2.0);
    let c2 = app.render();
    assert_eq!(
        (
            c2.pixel(100, 18),
            c2.pixel(100, 21),
            c2.pixel(100, 22),
            c2.pixel(100, 17)
        ),
        (navy, navy, white, white)
    );
}
