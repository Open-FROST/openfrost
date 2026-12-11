//! These tests verify that a widget's edits to its own nodes through `node_mut` never unseal them.
//! A field the widget turns plain gets its secure role back, a sealed node the widget detaches
//! from its field stays below it, and a node whose parent the widget clears gets it back. `tests/owns_restore.rs` covers the `owns` entries.

mod publisher_support;
mod script_support;
mod secret_support;

use ofw_ui::{NodeId, Role};
use publisher_support::node;
use script_support::{assert_sealed, mount, script, secret, secure};

/// `OWN` is why `node_mut` must return a node the widget built now published. A `None` there would
/// skip the edit and let the test pass without testing anything, so the test panics instead.
const OWN: &str = "node_mut returned the widget's own node";

/// `ADDED` is why the inner node has an id once `with_node` ran the closure that adds it.
const ADDED: &str = "the closure added the inner node";

#[test]
fn a_widget_that_turns_its_own_secure_field_plain_keeps_it_secure() {
    let (field, echo) = (NodeId::next(), NodeId::next());
    let turner = script(move |b| {
        let id = b.with_node(secure(field, &[], b), |b| {
            let _ = b.add_leaf(secret(echo, b));
        });
        b.node_mut(id).expect(OWN).role = Role::TextField;
        Some(id)
    });
    let (mut app, queues) = mount(vec![turner]);
    let role = app.a11y_snapshot().node(field).map(|node| node.role);
    assert_eq!(role, Some(Role::SecureTextField), "the field turned plain");
    assert_sealed(&mut app, &queues);
}

#[test]
fn a_widget_that_detaches_its_own_sealed_node_from_its_field_keeps_it_sealed() {
    let (field, echo) = (NodeId::next(), NodeId::next());
    let detacher = script(move |b| {
        let mut inner = None;
        let id = b.with_node(secure(field, &[], b), |b| {
            inner = Some(b.add_leaf(secret(echo, b)));
        });
        b.node_mut(inner.expect(ADDED)).expect(OWN).parent = None;
        b.node_mut(id).expect(OWN).children.clear();
        Some(id)
    });
    let (mut app, queues) = mount(vec![detacher]);
    assert!(
        app.a11y_snapshot().node(echo).is_none(),
        "the echo left its field"
    );
    assert_sealed(&mut app, &queues);
}

#[test]
fn a_widget_that_clears_the_parent_of_its_own_node_gets_the_parent_back() {
    let (group, label) = (NodeId::next(), NodeId::next());
    let detacher = script(move |b| {
        let mut inner = None;
        let id = b.with_node(node(group, Role::Group, b), |b| {
            inner = Some(b.add_leaf(node(label, Role::Text, b)));
        });
        b.node_mut(inner.expect(ADDED)).expect(OWN).parent = None;
        Some(id)
    });
    let (app, _) = mount(vec![detacher]);
    let snap = app.a11y_snapshot();
    snap.validate().expect("the tree is valid");
    let parent = snap.node(label).and_then(|node| node.parent);
    assert_eq!(parent, Some(group), "the label lost its parent");
}
