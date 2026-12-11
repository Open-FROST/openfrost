//! These tests verify that input for a node goes to the widget that published it, or that
//! declares it as a focus stop, and to no widget whose id merely names the node. Keys, targeted
//! events, actions, focus and the pointer capture all follow the publisher.

mod place_support;
mod publisher_support;
mod script_support;
mod secret_support;

use ofw_ui::{
    A11yAction, A11yKey, App, Column, Event, Key, Mods, MouseButton, NodeId, Point, Role, Size,
    States, Theme,
};
use place_support::{ear, Ear};
use publisher_support::node;
use script_support::script;

/// `Pair` is a column with an impostor first, whose id names the node `node`, and then the
/// publisher of `node`. The impostor publishes nothing.
struct Pair {
    app: App,
    node: NodeId,
    impostor: Ear,
    publisher: Ear,
}

/// `Ear` handles are cheap clones of the shared records, so the test keeps them after mounting.
fn handles(ear: &Ear) -> Ear {
    Ear {
        id: ear.id,
        node: ear.node,
        heard: ear.heard.clone(),
        acts: ear.acts.clone(),
        focused: ear.focused.clone(),
        captured: ear.captured.clone(),
    }
}

fn pair() -> Pair {
    let node = NodeId::next();
    let impostor = Ear {
        id: node,
        ..ear(None)
    };
    let publisher = ear(Some(node));
    let (seen_impostor, seen_publisher) = (handles(&impostor), handles(&publisher));
    let root = Column::new().push(impostor).push(publisher);
    let mut app = App::new(Box::new(root), Theme::light());
    app.resize(Size::new(200.0, 120.0), 1.0);
    Pair {
        app,
        node,
        impostor: seen_impostor,
        publisher: seen_publisher,
    }
}

fn press(at: Point) -> Event {
    Event::MouseDown {
        at,
        button: MouseButton::Left,
        mods: Mods::NONE,
        clicks: 1,
    }
}

/// `inside` gives a point inside the node `id` of `app`'s snapshot.
fn inside(app: &App, id: NodeId) -> Point {
    let node = app
        .a11y_snapshot()
        .node(id)
        .cloned()
        .expect("the node is published");
    node.bounds.origin().offset(4.0, 4.0)
}

#[test]
fn keys_for_a_node_go_to_its_publisher_and_not_to_a_widget_whose_id_names_it() {
    let mut pair = pair();
    assert!(
        pair.app.set_focus(Some(pair.node)).0,
        "the publisher's stop took no focus"
    );
    let _ = pair.app.handle(Event::Key {
        key: Key::Char('a'),
        mods: Mods::NONE,
        down: true,
    });
    assert_eq!(pair.publisher.heard.borrow().len(), 1);
    assert!(
        pair.impostor.heard.borrow().is_empty(),
        "the impostor took the key"
    );
}

#[test]
fn deliver_to_reaches_the_publisher_and_not_a_widget_whose_id_names_its_node() {
    let mut pair = pair();
    let _ = pair.app.deliver_to(pair.node, Event::MenuCommand(1));
    assert_eq!(pair.publisher.heard.borrow().len(), 1);
    assert!(
        pair.impostor.heard.borrow().is_empty(),
        "the impostor took the event"
    );
}

#[test]
fn actions_reach_the_publisher_and_not_a_widget_whose_id_names_its_node() {
    let mut pair = pair();
    let _ = pair.app.perform_a11y(pair.node, A11yAction::Press, None);
    assert_eq!(pair.publisher.acts.get(), 1);
    assert_eq!(pair.impostor.acts.get(), 0, "the impostor took the action");
}

#[test]
fn a_widget_whose_id_names_the_focused_node_is_not_told_it_holds_focus() {
    let mut pair = pair();
    assert!(pair.app.set_focus(Some(pair.node)).0);
    let _ = pair.app.handle(press(Point::new(4.0, 4.0)));
    assert_eq!(
        pair.impostor.heard.borrow().len(),
        1,
        "the click missed the impostor"
    );
    assert!(
        !pair.impostor.focused.get(),
        "the impostor holds the publisher's focus"
    );
    let _ = pair.app.handle(press(inside(&pair.app, pair.node)));
    assert!(
        pair.publisher.focused.get(),
        "the publisher lost its own focus"
    );
}

#[test]
fn a_widget_whose_id_names_the_captured_node_does_not_hold_the_capture() {
    let mut pair = pair();
    let _ = pair.app.handle(press(inside(&pair.app, pair.node)));
    let _ = pair.app.handle(press(inside(&pair.app, pair.node)));
    assert!(
        pair.publisher.captured.get(),
        "the publisher lost its capture"
    );
    let _ = pair.app.handle(press(Point::new(4.0, 4.0)));
    assert_eq!(
        pair.impostor.heard.borrow().len(),
        1,
        "the click missed the impostor"
    );
    assert!(
        !pair.impostor.captured.get(),
        "the impostor holds the publisher's capture"
    );
}

#[test]
fn a_widget_without_a_node_whose_id_names_a_modal_node_stays_outside_the_modal() {
    let key = A11yKey::widget("dialog");
    let mut app = App::new(Box::new(Column::new()), Theme::light());
    let dialog = app.id_for_key(key.clone());
    let lurker = Ear {
        id: dialog,
        ..ear(None)
    };
    let heard = lurker.heard.clone();
    let modal = script(move |b| {
        let mut node = node(b.id_for_key(key.clone()), Role::Dialog, b);
        node.states = States::MODAL;
        Some(b.add_leaf(node))
    });
    let _ = app.set_root(Box::new(Column::new().push(lurker).push(modal)));
    app.resize(Size::new(200.0, 120.0), 1.0);
    assert!(!app.is_locked());
    let _ = app.handle(press(Point::new(4.0, 4.0)));
    let _ = app.handle(Event::Text("b".into()));
    let _ = app.deliver_to(dialog, Event::MenuCommand(1));
    assert!(
        heard.borrow().is_empty(),
        "the lurker heard {:?}",
        heard.borrow()
    );
}

/// This color is the light theme's focus ring.
const RING: u32 = 0xFF10_2F3B;

#[test]
fn the_focus_ring_goes_to_the_publisher_and_not_to_a_widget_whose_id_names_its_node() {
    let mut pair = pair();
    assert!(pair.app.set_focus(Some(pair.node)).0);
    let canvas = pair.app.render();
    // The impostor covers y 0 to 32 and the publisher y 32 to 64. A ring sits outside its control.
    let below = |y| canvas.pixel(60, y) == RING;
    assert!(below(65), "the publisher has no ring below it");
    assert!(!below(33), "the impostor got a ring");
}
