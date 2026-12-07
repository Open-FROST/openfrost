//! These tests verify that the toolkit builds every widget's nodes once, in that widget's own
//! scope. A container places a child with `build_child`, and the toolkit places every child the
//! container left out. A child built twice, or a widget placed that isn't a child, locks the window.

mod place_support;
mod publisher_support;

use ofw_ui::{App, NodeId, Role, Theme, Widget};
use place_support::{ear, holder, parent_of, Holder, Mode};

fn kids(nodes: &[NodeId]) -> Vec<Box<dyn Widget>> {
    let ear = |&node| -> Box<dyn Widget> { Box::new(ear(Some(node))) };
    nodes.iter().map(ear).collect()
}

fn mount(holder: Holder) -> App {
    App::new(Box::new(holder), Theme::light())
}

#[test]
fn a_child_the_holder_places_publishes_where_it_is_placed() {
    let kid = NodeId::next();
    let group = holder(Some(Role::Group), Mode::Place, kids(&[kid]));
    let id = group.id;
    let app = mount(group);
    assert!(!app.is_locked(), "a placed child locked the window");
    assert_eq!(parent_of(&app, kid), Some(id));
}

#[test]
fn children_the_holder_leaves_out_publish_under_its_node_in_order() {
    let (first, second) = (NodeId::next(), NodeId::next());
    let group = holder(Some(Role::Group), Mode::Skip, kids(&[first, second]));
    let id = group.id;
    let app = mount(group);
    assert!(!app.is_locked(), "a child left out locked the window");
    let snap = app.a11y_snapshot();
    let children = snap.node(id).map(|node| node.children.clone());
    assert_eq!(children, Some(vec![first, second]));
}

#[test]
fn a_child_of_a_holder_without_a_node_publishes_under_the_open_node() {
    let kid = NodeId::next();
    let inner = holder(None, Mode::Skip, kids(&[kid]));
    let outer = holder(Some(Role::Group), Mode::Place, vec![Box::new(inner)]);
    let id = outer.id;
    let app = mount(outer);
    assert_eq!(parent_of(&app, kid), Some(id));
}

#[test]
fn a_direct_build_a11y_call_builds_the_child_twice_and_locks_the_window() {
    let app = mount(holder(
        Some(Role::Group),
        Mode::Direct,
        kids(&[NodeId::next()]),
    ));
    assert!(app.is_locked(), "a child built twice published");
}

#[test]
fn placing_a_child_twice_locks_the_window() {
    let app = mount(holder(
        Some(Role::Group),
        Mode::Twice,
        kids(&[NodeId::next()]),
    ));
    assert!(app.is_locked(), "a child placed twice published");
}

#[test]
fn placing_a_widget_that_is_not_a_child_locks_the_window() {
    let app = mount(holder(Some(Role::Group), Mode::Stranger, Vec::new()));
    assert!(app.is_locked(), "a stranger published");
}
