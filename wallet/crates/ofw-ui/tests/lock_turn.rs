//! These tests verify that a lock and an unlock each count as a secure turn. A platform compares
//! `App::focus_changes` around a dispatch, so it stops a key press at either turn, even when no
//! node holds focus.

mod publisher_support;
mod script_support;

use std::cell::Cell;
use std::rc::Rc;

use ofw_ui::{App, Column, NodeId, Role, Theme};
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
