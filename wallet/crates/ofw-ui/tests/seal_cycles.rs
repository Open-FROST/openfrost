//! These tests verify the seal when ownership runs in a cycle. A field never hides its own
//! ancestors, but another field that owns into the cycle still hides everything it reaches. A
//! cycle names each node by one id, so it never locks the window.

mod publisher_support;
mod script_support;
mod secret_support;

use ofw_ui::{NodeId, Role};
use publisher_support::node;
use script_support::{assert_sealed, mount, script, secret, secure};

#[test]
fn second_field_that_owns_into_a_cycle_hides_the_first_fields_group() {
    let [first, group, echo, link, second] = [(); 5].map(|_| NodeId::next());
    let tangled = script(move |b| {
        b.with_node(node(group, Role::Group, b), |b| {
            b.add_leaf(secure(first, &[link], b));
            b.add_leaf(secret(echo, b));
        });
        let mut back = node(link, Role::Text, b);
        back.relations.owns.push(group);
        b.add_leaf(back);
        Some(b.add_leaf(secure(second, &[link], b)))
    });
    let (mut app, queues) = mount(vec![tangled]);
    assert!(!app.is_locked(), "an ownership cycle locked the window");
    let snap = app.a11y_snapshot();
    assert!(
        snap.node(group).is_none(),
        "the second field left the group in place"
    );
    assert!(snap.node(second).is_some());
    assert_sealed(&mut app, &queues);
}

#[test]
fn field_whose_owned_node_owns_its_group_keeps_the_group() {
    let [field, group, link] = [(); 3].map(|_| NodeId::next());
    let tangled = script(move |b| {
        b.with_node(node(group, Role::Group, b), |b| {
            b.add_leaf(secure(field, &[link], b));
        });
        let mut back = node(link, Role::Text, b);
        back.relations.owns.push(group);
        Some(b.add_leaf(back))
    });
    let (mut app, queues) = mount(vec![tangled]);
    assert!(!app.is_locked(), "an ownership cycle locked the window");
    let snap = app.a11y_snapshot();
    let kept = [field, group].map(|id| snap.node(id).is_some());
    assert_eq!(kept, [true; 2], "the field hid its own group");
    assert!(snap.node(link).is_none(), "the owned node stayed");
    assert_sealed(&mut app, &queues);
}
