//! These tests verify that the seal walk reaches every node below and owned by a secure field,
//! even when the field owns an id that isn't in the tree, such as a hidden popup.

mod publisher_support;
mod script_support;
mod secret_support;

use ofw_ui::{NodeId, Role};
use publisher_support::node;
use script_support::{assert_sealed, mount, script, secret, secure};

#[test]
fn field_that_owns_a_missing_id_still_seals_its_subtree() {
    let [field, group, echo, popup] = [(); 4].map(|_| NodeId::next());
    let owner = script(move |b| {
        Some(b.with_node(secure(field, &[popup], b), |b| {
            b.with_node(node(group, Role::Group, b), |b| {
                b.add_leaf(secret(echo, b));
            });
        }))
    });
    let (mut app, queues) = mount(vec![owner]);
    let snap = app.a11y_snapshot();
    assert!(snap.node(echo).is_none(), "the echo below the group stayed");
    assert_sealed(&mut app, &queues);
}

#[test]
fn field_that_owns_a_missing_id_still_seals_what_it_owns_beside_it() {
    let [field, bridge_group, echo, popup] = [(); 4].map(|_| NodeId::next());
    let owner = script(move |b| Some(b.add_leaf(secure(field, &[bridge_group, popup], b))));
    let bridge = script(move |b| {
        let mut group = node(bridge_group, Role::Group, b);
        group.relations.owns.push(echo);
        Some(b.add_leaf(group))
    });
    let helper = script(move |b| Some(b.add_leaf(secret(echo, b))));
    let (mut app, queues) = mount(vec![owner, bridge, helper]);
    let snap = app.a11y_snapshot();
    assert!(snap.node(echo).is_none(), "the owned echo stayed");
    assert_sealed(&mut app, &queues);
}
