//! Unit tests for macOS `NSAccessibility` notification filtering and protected-content retry.

use std::sync::atomic::AtomicBool;

use super::*;
use ofw_ui::Rect;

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
    let mut posts = Vec::new();
    collect_event_posts(&events, &snap, false, &mut posts);
    let names: Vec<&str> = posts.iter().map(|p| p.name).collect();
    assert_eq!(
        names,
        vec![
            "AXFocusedUIElementChanged",
            "AXTitleChanged",
            "AXSelectedTextChanged"
        ]
    );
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
