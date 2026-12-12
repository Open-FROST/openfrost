//! Unit tests for macOS `NSAccessibility` notification diffing, routing and protected-content retry.

use std::sync::atomic::AtomicBool;

use super::*;
use crate::a11y::notify_state::{PostTarget, PrevA11yState};
use ofw_ui::{A11yEvent, A11yNode, A11ySnapshot, NodeId, Rect, Role, States, TableInfo};

fn pair_snapshot(sec: NodeId, plain: NodeId) -> A11ySnapshot {
    let root = NodeId::next();
    let mut root_n = A11yNode::new(root, Role::Window, "W", Rect::new(0.0, 0.0, 200.0, 100.0));
    root_n.children = vec![sec, plain];
    let sec_n = A11yNode::new(
        sec,
        Role::SecureTextField,
        "Pw",
        Rect::new(0.0, 0.0, 100.0, 30.0),
    );
    let plain_n = A11yNode::new(
        plain,
        Role::TextField,
        "Addr",
        Rect::new(0.0, 40.0, 100.0, 30.0),
    );
    A11ySnapshot {
        revision: 1,
        root,
        nodes: vec![root_n, sec_n, plain_n],
        focus: Some(sec),
        active_descendant: None,
        events: Vec::new(),
        locked: false,
    }
}

fn suppressed_secure_events(sec: NodeId) -> Vec<A11yEvent> {
    vec![
        A11yEvent::CaretChanged { id: sec, caret: 3 },
        A11yEvent::SelectionTextChanged {
            id: sec,
            selection: (0, 3),
        },
        A11yEvent::TextChanged {
            id: sec,
            range: (0, 0),
            inserted: "x".into(),
        },
        A11yEvent::ValueChanged(sec),
        A11yEvent::StateChanged(sec),
        A11yEvent::SelectionChanged(sec),
        A11yEvent::CompositionUpdated {
            id: sec,
            range: (0, 1),
            text: "x".into(),
        },
        A11yEvent::CompositionCommitted {
            id: sec,
            text: "x".into(),
        },
    ]
}

#[test]
fn secure_field_drops_caret_selection_text_and_value_notifications() {
    let (sec, plain) = (NodeId::next(), NodeId::next());
    let snap = pair_snapshot(sec, plain);
    let mut events = suppressed_secure_events(sec);
    events.push(A11yEvent::FocusChanged(sec));
    events.push(A11yEvent::NameChanged(sec));
    events.push(A11yEvent::CaretChanged {
        id: plain,
        caret: 1,
    });
    let mut prev = PrevA11yState::default();
    let posts = prev.plan_posts(&events, &snap, false, false);
    let names: Vec<&str> = posts.iter().map(|p| p.name).collect();
    assert_eq!(
        names,
        vec![
            "AXFocusedUIElementChanged",
            "AXTitleChanged",
            "AXSelectedTextChanged",
        ]
    );
}

#[test]
fn focus_clear_targets_application_and_unchanged_state_suppresses_value() {
    let (sec, plain) = (NodeId::next(), NodeId::next());
    let mut snap = pair_snapshot(sec, plain);
    let mut prev = PrevA11yState::default();
    let _ = prev.plan_posts(&[], &snap, false, false);

    snap.focus = None;
    snap.nodes[2].states.insert(States::DISABLED);
    let posts = prev.plan_posts(
        &[
            A11yEvent::FocusChanged(snap.root),
            A11yEvent::StateChanged(plain),
        ],
        &snap,
        false,
        false,
    );
    assert!(posts
        .iter()
        .any(|p| p.name == "AXFocusedUIElementChanged" && p.target == PostTarget::Application));
    assert!(!posts.iter().any(|p| p.name == "AXValueChanged"));
}

fn tbl_info(rows: usize, cols: usize, row: Option<usize>) -> TableInfo {
    TableInfo {
        rows,
        cols,
        row,
        col: None,
        row_span: usize::from(row.is_some()),
        col_span: usize::from(row.is_some()),
        sort: None,
    }
}

fn node_with(id: NodeId, role: Role, name: &str, children: Vec<NodeId>) -> A11yNode {
    let mut n = A11yNode::new(id, role, name, Rect::new(0.0, 0.0, 100.0, 20.0));
    n.children = children;
    n
}

fn list_and_table_snapshot() -> (A11ySnapshot, NodeId, NodeId, NodeId, NodeId, NodeId) {
    let (r, list, item, tbl) = (
        NodeId::next(),
        NodeId::next(),
        NodeId::next(),
        NodeId::next(),
    );
    let (r1, cell) = (NodeId::next(), NodeId::next());
    let mut tbl_n = node_with(tbl, Role::Table, "T", vec![r1]);
    tbl_n.table_info = Some(tbl_info(10, 1, None));
    let nodes = vec![
        node_with(r, Role::Window, "W", vec![list, tbl]),
        node_with(list, Role::List, "L", vec![item]),
        node_with(item, Role::ListItem, "I", vec![]),
        tbl_n,
        node_with(r1, Role::Row, "R1", vec![cell]),
        node_with(cell, Role::Cell, "C", vec![]),
    ];
    let snap = A11ySnapshot {
        revision: 1,
        root: r,
        nodes,
        focus: None,
        active_descendant: None,
        events: Vec::new(),
        locked: false,
    };
    (snap, list, item, tbl, r1, cell)
}

#[test]
fn selection_retargets_list_item_cell_and_new_selected_table_row() {
    let (mut snap, list, item, tbl, r1, cell) = list_and_table_snapshot();
    let mut prev = PrevA11yState::default();
    let _ = prev.plan_posts(&[], &snap, false, false);
    let r2 = NodeId::next();
    let mut r2_n = node_with(r2, Role::Row, "R2", vec![]);
    r2_n.states = States::SELECTED;
    r2_n.table_info = Some(tbl_info(0, 0, Some(5)));
    snap.nodes[3].children = vec![r1, r2];
    snap.nodes.push(r2_n);
    let evs = [
        A11yEvent::SelectionChanged(item),
        A11yEvent::SelectionChanged(cell),
        A11yEvent::Reordered(tbl),
    ];
    let posts = prev.plan_posts(&evs, &snap, false, false);
    let has = |t: PostTarget, n: &str| posts.iter().any(|p| p.target == t && p.name == n);
    assert!(has(PostTarget::Node(list), "AXSelectedChildrenChanged"));
    assert!(has(PostTarget::Node(tbl), "AXSelectedCellsChanged"));
    assert!(has(PostTarget::Node(tbl), "AXSelectedRowsChanged"));
    assert!(!posts.iter().any(|p| p.name == "AXRowCountChanged"));
}

#[test]
fn enable_protected_content_retries_after_failure_and_caches_success() {
    let flag = AtomicBool::new(false);
    let mut calls = 0usize;
    assert!(!enable_protected_content_with(&flag, || {
        calls += 1;
        false
    }));
    assert_eq!(calls, 1);
    assert!(enable_protected_content_with(&flag, || {
        calls += 1;
        true
    }));
    assert_eq!(calls, 2);
    assert!(enable_protected_content_with(&flag, || {
        calls += 1;
        false
    }));
    assert_eq!(calls, 2);
}
