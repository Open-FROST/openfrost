//! Unit tests for re-checking planned notification targets against the live accessibility tree.

use super::*;
use ofw_ui::{A11yNode, Rect, States};

const VALUE_CHANGED: &str = "AXValueChanged";

struct Fixture {
    secure: NodeId,
    plain: NodeId,
    hidden: NodeId,
    snap: A11ySnapshot,
}

/// `fixture` builds a window with a secure field, a plain field and an inaccessible field.
fn fixture() -> Fixture {
    let [root, secure, plain, hidden] = [(); 4].map(|()| NodeId::next());
    let node = |id, role| A11yNode::new(id, role, "N", Rect::new(0.0, 0.0, 50.0, 20.0));
    let mut root_n = node(root, Role::Window);
    root_n.children = vec![secure, plain, hidden];
    let mut nodes = vec![root_n, node(secure, Role::SecureTextField)];
    nodes.extend([node(plain, Role::TextField), node(hidden, Role::TextField)]);
    for n in &mut nodes[1..] {
        n.parent = Some(root);
    }
    nodes[2].states = States::FOCUSABLE;
    nodes[3].states = States::INACCESSIBLE;
    let snap = A11ySnapshot {
        revision: 1,
        root,
        nodes,
        focus: None,
        active_descendant: None,
        events: Vec::new(),
        locked: false,
    };
    Fixture {
        secure,
        plain,
        hidden,
        snap,
    }
}

/// `assert_valid` fails the test when `snap` is a snapshot the toolkit could not publish.
fn assert_valid(snap: &A11ySnapshot) {
    if let Err(err) = snap.validate() {
        panic!("invalid fixture: {err}");
    }
}

fn allowed(fx: &Fixture, target: PostTarget, name: &'static str) -> bool {
    assert_valid(&fx.snap);
    let tree = EffectiveTree::build(&fx.snap);
    post_allowed(&fx.snap, &tree, &PlannedPost::simple(target, name))
}

#[test]
fn secure_field_content_posts_are_dropped_at_delivery() {
    let fx = fixture();
    assert!(!allowed(&fx, PostTarget::Node(fx.secure), VALUE_CHANGED));
    assert!(allowed(&fx, PostTarget::Node(fx.plain), VALUE_CHANGED));
    assert!(allowed(&fx, PostTarget::Node(fx.secure), "AXTitleChanged"));
}

#[test]
fn focus_posts_must_name_the_live_focus() {
    let mut fx = fixture();
    fx.snap.nodes[2].states.insert(States::FOCUSED);
    fx.snap.focus = Some(fx.plain);
    assert!(allowed(&fx, PostTarget::Node(fx.plain), AX_FOCUSED_CHANGED));
    assert!(!allowed(
        &fx,
        PostTarget::Node(fx.secure),
        AX_FOCUSED_CHANGED
    ));
    assert!(!allowed(&fx, PostTarget::Application, AX_FOCUSED_CHANGED));
    fx.snap.nodes[2].states.remove(States::FOCUSED);
    fx.snap.focus = None;
    assert!(allowed(&fx, PostTarget::Application, AX_FOCUSED_CHANGED));
}

#[test]
fn posts_to_nodes_outside_the_effective_tree_are_skipped() {
    let fx = fixture();
    assert!(!allowed(&fx, PostTarget::Node(fx.hidden), VALUE_CHANGED));
    assert!(!allowed(
        &fx,
        PostTarget::Node(NodeId::next()),
        VALUE_CHANGED
    ));
    assert!(allowed(&fx, PostTarget::View, "AXLayoutChanged"));
}
