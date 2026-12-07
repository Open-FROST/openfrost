//! These tests verify what a lock and an unlock end. Each counts as a secure turn: a platform
//! compares `App::focus_changes` around a dispatch, so it stops a key press at either turn, even
//! when no node holds focus. A lock also ends a live pointer capture.

mod common;
mod publisher_support;
mod script_support;
mod secret_support;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use common::PointerProbe;
use ofw_ui::{
    App, AppEffect, Column, Cursor, Event, Mods, MouseButton, NodeId, Point, Role, Size, Theme,
};
use publisher_support::node;
use script_support::{script, Script};

/// `group_when` publishes a plain group under `id` while `shown` holds.
fn group_when(id: NodeId, shown: &Rc<Cell<bool>>) -> Script {
    let shown = shown.clone();
    script(move |b| shown.get().then(|| b.add_leaf(node(id, Role::Group, b))))
}

#[test]
fn lock_and_unlock_without_focus_each_count_a_focus_change() {
    let (taken, copy) = (NodeId::next(), Rc::new(Cell::new(false)));
    let root = Column::new()
        .push(group_when(taken, &Rc::new(Cell::new(true))))
        .push(group_when(taken, &copy));
    let mut app = App::new(Box::new(root), Theme::light());
    assert_eq!(app.focus(), None);
    let start = app.focus_changes();

    copy.set(true);
    let _ = app.update_root(|_, _| ());
    assert!(app.is_locked(), "the copy didn't lock the window");
    assert!(app.a11y_snapshot().is_secure_focus());
    assert_eq!(
        app.focus_changes(),
        start + 1,
        "the lock was no secure turn"
    );

    copy.set(false);
    let _ = app.update_root(|_, _| ());
    assert!(!app.is_locked(), "the lock outlived the copy");
    assert!(!app.a11y_snapshot().is_secure_focus());
    assert_eq!(
        app.focus_changes(),
        start + 2,
        "the unlock was no secure turn"
    );
}

fn press(at: Point) -> Event {
    let (button, mods, clicks) = (MouseButton::Left, Mods::NONE, 1);
    Event::MouseDown {
        at,
        button,
        mods,
        clicks,
    }
}

fn release(at: Point) -> Event {
    let (button, mods) = (MouseButton::Left, Mods::NONE);
    Event::MouseUp { at, button, mods }
}

/// `Points` records the points a pointer probe got.
type Points = Rc<RefCell<Vec<Point>>>;

/// `probe_and_copy` mounts a pointer probe, a plain group and a copy of the group's id that shows
/// while the returned flag holds. It returns the app, the points the probe got and the flag.
fn probe_and_copy() -> (App, Points, Rc<Cell<bool>>) {
    let points = Rc::new(RefCell::new(Vec::new()));
    let probe = PointerProbe::new(NodeId::next(), Size::new(80.0, 32.0), points.clone());
    let (taken, copy) = (NodeId::next(), Rc::new(Cell::new(false)));
    let root = Column::new()
        .push(probe)
        .push(group_when(taken, &Rc::new(Cell::new(true))))
        .push(group_when(taken, &copy));
    let mut app = App::new(Box::new(root), Theme::light());
    app.resize(Size::new(200.0, 120.0), 1.0);
    (app, points, copy)
}

#[test]
fn lock_ends_a_pointer_capture_without_focus() {
    let (mut app, points, copy) = probe_and_copy();
    let down = app.handle(press(Point::new(10.0, 10.0)));
    assert!(down.contains(&AppEffect::SetCursor(Cursor::Pointer)));
    assert_eq!(app.focus(), None);

    copy.set(true);
    let locked = app.update_root(|_, _| ());
    assert!(app.is_locked(), "the copy didn't lock the window");
    let reset = AppEffect::SetCursor(Cursor::Default);
    assert!(locked.contains(&reset), "the drag cursor outlived the lock");

    copy.set(false);
    let _ = app.update_root(|_, _| ());
    assert!(!app.is_locked(), "the lock outlived the copy");
    let at = Point::new(150.0, 90.0);
    let _ = app.handle(Event::MouseMove {
        at,
        mods: Mods::NONE,
    });
    let _ = app.handle(release(at));
    assert_eq!(points.borrow().len(), 1, "the capture outlived the lock");
}
