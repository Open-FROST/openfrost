//! These tests verify that a `Row` or `Column` that publishes a node of its own keeps the actions
//! on that node. The toolkit hands an action only to the node's publisher, so a child that trusts
//! that never acts on its container's node.

mod place_support;
mod publisher_support;

use ofw_ui::{A11yAction, App, Column, NodeId, Role, Row, Size, Theme, Widget};
use place_support::ear;

/// `acts_on_container` mounts `container` with an `Ear` pushed in by `push`, runs a caret move on
/// the container's own node and gives how many actions the ear took.
fn acts_on_container<W: Widget + 'static>(
    container: W,
    push: fn(W, Box<dyn Widget>) -> W,
) -> usize {
    let child = ear(Some(NodeId::next()));
    let acts = child.acts.clone();
    let container = push(container, Box::new(child));
    let id = container.id();
    let mut app = App::new(Box::new(container), Theme::light());
    app.resize(Size::new(200.0, 120.0), 1.0);
    let _ = app.perform_a11y(id, A11yAction::SetCaret(0), None);
    acts.get()
}

#[test]
fn a_column_keeps_the_actions_on_its_own_node_from_its_children() {
    let column = Column::new().with_a11y(Role::SecureTextField, "Pin");
    let acts = acts_on_container(column, |c, child| c.push_boxed(child));
    assert_eq!(acts, 0, "the column handed its action to a child");
}

#[test]
fn a_row_keeps_the_actions_on_its_own_node_from_its_children() {
    let row = Row::new().with_a11y(Role::SecureTextField, "Pin");
    let acts = acts_on_container(row, |r, child| r.push_boxed(child));
    assert_eq!(acts, 0, "the row handed its action to a child");
}
