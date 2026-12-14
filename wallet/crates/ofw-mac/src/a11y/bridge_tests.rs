//! Unit tests for `A11yBridge` lock teardown and custom action token pruning.

use super::*;
use ofw_ui::{A11yAction, A11yNode, A11yValue, Column, CustomAction, Rect, Role, TextField, Theme};

#[test]
fn lock_teardown_leaves_the_unlock_step_events_to_the_next_sync() {
    let id = NodeId::next();
    let field = TextField::new().with_id(id);
    let mut app = App::new(Box::new(Column::new().push(field)), Theme::light());
    let mut bridge = A11yBridge::new();
    let _ = bridge.prepare_sync(1, &mut app);
    let text = Some(A11yValue::Text("x".into()));
    let _ = app.perform_a11y(id, A11yAction::SetText, text);
    let _ = bridge.prepare_lock_teardown_sync(1);
    let plan = bridge.prepare_sync(1, &mut app);
    let target = PostTarget::Node(id);
    assert!(plan
        .posts
        .iter()
        .any(|p| p.target == target && p.name == "AXValueChanged"));
}

/// `hidden_button_snapshot` puts a button offering a custom action under an inaccessible group.
fn hidden_button_snapshot(button: NodeId) -> A11ySnapshot {
    let (root, group) = (NodeId::next(), NodeId::next());
    let node = |id, role| A11yNode::new(id, role, "N", Rect::new(0.0, 0.0, 50.0, 20.0));
    let (mut root_n, mut group_n, mut button_n) = (
        node(root, Role::Window),
        node(group, Role::Group),
        node(button, Role::Button),
    );
    root_n.children = vec![group];
    (group_n.parent, group_n.children) = (Some(root), vec![button]);
    group_n.states = States::INACCESSIBLE;
    button_n.parent = Some(group);
    button_n.actions.custom.push(CustomAction {
        id: "send".into(),
        name: "Send".into(),
    });
    A11ySnapshot {
        revision: 1,
        root,
        nodes: vec![root_n, group_n, button_n],
        focus: None,
        active_descendant: None,
        events: Vec::new(),
        locked: false,
    }
}

#[test]
fn a_hidden_node_loses_its_action_tokens() {
    let button = NodeId::next();
    let mut bridge = A11yBridge::new();
    let send = [CustomActionKind::Widget("send".into())];
    let token = bridge.sync_node_custom_actions(button, &send)[0];
    let snapshot = hidden_button_snapshot(button);
    let _ = bridge.prepare_unlocked_sync(1, &[], &snapshot, Vec::new());
    assert!(bridge.lookup_custom_action(token).is_none());
}
