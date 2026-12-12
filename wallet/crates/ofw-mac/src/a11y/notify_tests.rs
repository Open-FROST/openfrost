//! Unit tests for macOS `NSAccessibility` notification filtering and scrubbing.

use super::*;
use crate::a11y::runtime::create_element;
use crate::objc::{AutoreleasePool, NIL};
use ofw_ui::Rect;

fn pair_snapshot(sec: NodeId, plain: NodeId) -> (A11ySnapshot, BTreeMap<NodeId, OwnedObj>) {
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
    let snap = A11ySnapshot {
        revision: 1,
        root,
        nodes: vec![root_n, sec_n, plain_n],
        focus: Some(sec),
        active_descendant: None,
        events: Vec::new(),
        locked: false,
    };
    let mut elements = BTreeMap::new();
    elements.insert(sec, create_element(sec));
    elements.insert(plain, create_element(plain));
    (snap, elements)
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
    let _pool = AutoreleasePool::new();
    let (sec, plain) = (NodeId::next(), NodeId::next());
    let (snap, elements) = pair_snapshot(sec, plain);
    let mut events = suppressed_secure_events(sec);
    events.push(A11yEvent::FocusChanged(sec));
    events.push(A11yEvent::NameChanged(sec));
    events.push(A11yEvent::CaretChanged {
        id: plain,
        caret: 1,
    });
    let mut posts = Vec::new();
    collect_event_posts(&events, &snap, &elements, NIL, false, &mut posts);
    let names: Vec<&str> = posts.iter().map(|(_, n)| *n).collect();
    assert_eq!(
        names,
        vec![
            "AXFocusedUIElementChanged",
            "AXTitleChanged",
            "AXSelectedTextChanged"
        ]
    );
}
