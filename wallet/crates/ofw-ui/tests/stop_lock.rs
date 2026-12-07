//! These tests verify that a focus stop names a node that its widget, or a widget below it,
//! published. Keys for such a stop go to the widget that declares it. A stop on any other
//! published node locks the window, and a stop on a node nobody published takes no focus.

mod lock_support;
mod place_support;
mod publisher_support;
mod script_support;
mod secret_support;

use ofw_ui::{App, Column, Event, Key, Mods, NodeId, NodeIdMap, Role, Theme};
use place_support::{ear, holder, Mode};
use publisher_support::{
    echo, escape, field, queue_secret, seed_key, writes_clipboard, Decoy, Field, Slot,
};
use script_support::button;

fn key(key: Key) -> Event {
    Event::Key {
        key,
        mods: Mods::NONE,
        down: true,
    }
}

#[test]
fn a_stop_that_names_an_unrelated_widgets_node_locks_the_window() {
    let taken = NodeId::next();
    let decoy = Decoy {
        id: NodeId::next(),
        stops: vec![taken],
    };
    let root = Column::new().push(button(taken)).push(decoy);
    let mut app = App::new(Box::new(root), Theme::light());
    lock_support::assert_locked(&app);
    lock_support::assert_input_dropped(&mut app, &[taken]);
}

#[test]
fn keys_for_a_stop_on_a_childs_node_go_to_the_widget_that_declares_it() {
    let stop = NodeId::next();
    let kid = ear(Some(stop));
    let kid_heard = kid.heard.clone();
    let mut group = holder(Some(Role::Group), Mode::Place, vec![Box::new(kid)]);
    group.stops = vec![stop];
    let heard = group.heard.clone();
    let mut app = App::new(Box::new(group), Theme::light());
    assert!(
        app.set_focus(Some(stop)).0,
        "the declared stop took no focus"
    );
    let _ = app.handle(key(Key::Char('a')));
    assert_eq!(heard.borrow().len(), 1, "the declarer missed the key");
    assert!(
        kid_heard.borrow().is_empty(),
        "the child took its parent's key"
    );
}

#[test]
fn a_stop_on_a_node_nobody_published_takes_no_focus_and_locks_nothing() {
    let ghost = NodeId::next();
    let decoy = Decoy {
        id: NodeId::next(),
        stops: vec![ghost],
    };
    let mut app = App::new(Box::new(Column::new().push(decoy)), Theme::light());
    assert!(!app.is_locked(), "a stop on nothing locked the window");
    assert!(
        !app.set_focus(Some(ghost)).0,
        "a stop on nothing took focus"
    );
}

#[test]
fn decoy_that_names_a_secure_field_as_its_stops_locks_the_window() {
    let mut id_map = NodeIdMap::new();
    let taken = id_map.id_for_key(seed_key());
    let child = echo(false);
    let (sealed, escapes) = (child.node, child.escapes.clone());
    let secure = Field {
        child: Some(child),
        ..field(Slot::Key(seed_key()))
    };
    let queued = secure.queued.clone();
    let decoy = Decoy {
        id: NodeId::next(),
        stops: vec![taken, sealed],
    };
    let root = Column::new().push(secure).push(decoy);
    let mut app = App::with_id_map(Box::new(root), Theme::light(), id_map);
    lock_support::assert_locked(&app);
    queue_secret(&queued);
    assert!(!writes_clipboard(&app.update_root(|_, _| ())));
    assert!(!writes_clipboard(&app.handle(escape())));
    assert_eq!(escapes.get(), 0);
}
