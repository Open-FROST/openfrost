//! These tests verify the pure macOS accessibility role, geometry, notification and hit maps.

use ofw_mac::a11y::map::{
    announcement_priority, hit, notifications, ns_role, priority, screen_frame, PRIORITY_HIGH,
    PRIORITY_MEDIUM,
};
use ofw_ui::{
    A11yEvent, A11yNode, A11ySnapshot, Announcement, NodeId, Point, Politeness, Priority, Rect,
    Role, States,
};

/// `build_snapshot` links each child back to its parent and fails on an unpublishable snapshot.
fn build_snapshot(root: NodeId, mut nodes: Vec<A11yNode>, locked: bool) -> A11ySnapshot {
    let links: Vec<(NodeId, NodeId)> = nodes
        .iter()
        .flat_map(|n| n.children.iter().map(move |&child| (child, n.id)))
        .collect();
    for (child, parent) in links {
        if let Some(node) = nodes.iter_mut().find(|n| n.id == child) {
            node.parent = Some(parent);
        }
    }
    let (revision, focus, active_descendant, events) = (1, None, None, Vec::new());
    let snap = A11ySnapshot {
        revision,
        root,
        nodes,
        focus,
        active_descendant,
        events,
        locked,
    };
    snap.validate().expect("a publishable fixture");
    snap
}

fn node(id: NodeId, role: Role, bounds: Rect, children: Vec<NodeId>) -> A11yNode {
    let mut item = A11yNode::new(id, role, role.as_str(), bounds);
    item.children = children;
    item
}

const EXPECTED_ROLES: [(Role, &str, Option<&str>); 34] = [
    (Role::Window, "AXWindow", Some("AXStandardWindow")),
    (Role::Navigation, "AXGroup", Some("AXLandmarkNavigation")),
    (Role::Main, "AXGroup", Some("AXLandmarkMain")),
    (Role::Header, "AXGroup", Some("AXLandmarkBanner")),
    (Role::StatusBar, "AXGroup", Some("AXApplicationStatus")),
    (Role::Group, "AXGroup", None),
    (Role::Dialog, "AXGroup", Some("AXDialog")),
    (Role::AlertDialog, "AXGroup", Some("AXSystemDialog")),
    (Role::Heading, "AXHeading", None),
    (Role::Text, "AXStaticText", None),
    (Role::Link, "AXLink", None),
    (Role::Image, "AXImage", None),
    (Role::Separator, "AXSplitter", None),
    (Role::Button, "AXButton", None),
    (Role::CheckBox, "AXCheckBox", None),
    (Role::RadioButton, "AXRadioButton", None),
    (Role::ComboBox, "AXComboBox", None),
    (Role::TextField, "AXTextField", None),
    (
        Role::SecureTextField,
        "AXTextField",
        Some("AXSecureTextField"),
    ),
    (Role::SearchField, "AXTextField", Some("AXSearchField")),
    (Role::Slider, "AXSlider", None),
    (Role::SpinButton, "AXIncrementor", None),
    (Role::ProgressBar, "AXProgressIndicator", None),
    (Role::Menu, "AXMenu", None),
    (Role::MenuItem, "AXMenuItem", None),
    (Role::CheckMenuItem, "AXMenuItem", Some("AXToggle")),
    (Role::RadioMenuItem, "AXMenuItem", None),
    (Role::List, "AXList", None),
    (Role::ListItem, "AXRow", None),
    (Role::Table, "AXTable", None),
    (Role::Row, "AXRow", Some("AXTableRow")),
    (Role::ColumnHeader, "AXButton", Some("AXSortButton")),
    (Role::RowHeader, "AXCell", None),
    (Role::Cell, "AXCell", None),
];

#[test]
fn all_34_roles_map_to_expected_ax_role_and_subrole() {
    assert_eq!(Role::ALL.len(), EXPECTED_ROLES.len());
    for (index, &(role, ax_role, ax_subrole)) in EXPECTED_ROLES.iter().enumerate() {
        assert_eq!(Role::ALL[index], role);
        assert_eq!(ns_role(role), (ax_role, ax_subrole));
        assert!(ax_role.starts_with("AX"));
    }
}

#[test]
fn screen_frame_flips_y_once_and_guards_invalid_numbers() {
    let rect = Rect::new(10.0, 20.0, 100.0, 30.0);
    assert_eq!(
        screen_frame(rect, 600.0, (0.0, 0.0)),
        (10.0, 550.0, 100.0, 30.0)
    );
    assert_eq!(
        screen_frame(rect, 600.0, (120.0, 80.0)),
        (130.0, 630.0, 100.0, 30.0)
    );
    let caret = Rect::new(12.0, 40.0, 0.0, 18.0);
    assert_eq!(
        screen_frame(caret, 200.0, (5.0, 10.0)),
        (17.0, 152.0, 0.0, 18.0)
    );
    let zero = (0.0, 0.0, 0.0, 0.0);
    let ok = Rect::new(0.0, 0.0, 10.0, 10.0);
    assert_eq!(
        screen_frame(Rect::new(f32::NAN, 0.0, 10.0, 10.0), 600.0, (0.0, 0.0)),
        zero
    );
    assert_eq!(
        screen_frame(Rect::new(0.0, 0.0, -1.0, 10.0), 600.0, (0.0, 0.0)),
        zero
    );
    assert_eq!(screen_frame(ok, f64::INFINITY, (0.0, 0.0)), zero);
    assert_eq!(screen_frame(ok, -10.0, (0.0, 0.0)), zero);
    assert_eq!(screen_frame(ok, f64::MAX, (0.0, f64::MAX)), zero);
}

#[test]
fn politeness_and_announcement_priorities_match_appkit_levels() {
    assert_eq!(priority(Politeness::Off), None);
    assert_eq!(priority(Politeness::Polite), Some(PRIORITY_MEDIUM));
    assert_eq!(priority(Politeness::Assertive), Some(PRIORITY_HIGH));
    assert_eq!(PRIORITY_MEDIUM, 50);
    assert_eq!(PRIORITY_HIGH, 90);
    assert_eq!(announcement_priority(Priority::Polite), 50);
    assert_eq!(announcement_priority(Priority::Assertive), 90);
}

#[test]
fn focus_lifecycle_and_announcement_events_map_cleanly() {
    let (id, child) = (NodeId::next(), NodeId::next());
    let active = A11yEvent::ActiveDescendantChanged {
        container: id,
        active: Some(child),
    };
    let cleared = A11yEvent::ActiveDescendantChanged {
        container: id,
        active: None,
    };
    let pairs = [
        (
            A11yEvent::FocusChanged(id),
            vec![("AXFocusedUIElementChanged", id)],
        ),
        (active, vec![("AXFocusedUIElementChanged", child)]),
        (cleared, vec![("AXFocusedUIElementChanged", id)]),
        (A11yEvent::Destroyed(id), vec![("AXUIElementDestroyed", id)]),
        (A11yEvent::Created(id), vec![("AXCreated", id)]),
        (
            A11yEvent::Announcement(Announcement::polite("Ready")),
            Vec::new(),
        ),
    ];
    for (ev, want) in pairs {
        assert_eq!(notifications(&ev), want);
    }
}

#[test]
fn mutation_and_row_events_map_to_expected_notifications() {
    let id = NodeId::next();
    let single = [
        (A11yEvent::NameChanged(id), "AXTitleChanged"),
        (A11yEvent::ValueChanged(id), "AXValueChanged"),
        (A11yEvent::StateChanged(id), "AXValueChanged"),
        (A11yEvent::SelectionChanged(id), "AXSelectedChildrenChanged"),
        (A11yEvent::Reordered(id), "AXLayoutChanged"),
        (A11yEvent::RowExpanded(id), "AXRowExpanded"),
        (A11yEvent::RowCollapsed(id), "AXRowCollapsed"),
    ];
    for (ev, name) in single {
        assert_eq!(notifications(&ev), vec![(name, id)]);
    }
}

#[test]
fn text_and_composition_events_map_to_value_and_selection_notifications() {
    let id = NodeId::next();
    let text = A11yEvent::TextChanged {
        id,
        range: (0, 0),
        inserted: "a".into(),
    };
    let caret = A11yEvent::CaretChanged { id, caret: 1 };
    let sel = A11yEvent::SelectionTextChanged {
        id,
        selection: (0, 2),
    };
    let comp = A11yEvent::CompositionUpdated {
        id,
        range: (0, 1),
        text: "a".into(),
    };
    let commit = A11yEvent::CompositionCommitted {
        id,
        text: "a".into(),
    };
    let both = vec![("AXValueChanged", id), ("AXSelectedTextChanged", id)];
    assert_eq!(notifications(&text), vec![("AXValueChanged", id)]);
    assert_eq!(notifications(&caret), vec![("AXSelectedTextChanged", id)]);
    assert_eq!(notifications(&sel), vec![("AXSelectedTextChanged", id)]);
    assert_eq!(notifications(&comp), both);
    assert_eq!(notifications(&commit), both);
}

#[test]
fn hit_picks_deepest_smallest_accessible_node_and_respects_clip() {
    let [r, g, b, c] = [(); 4].map(|()| NodeId::next());
    let mut clipped = node(c, Role::Button, Rect::new(20.0, 20.0, 40.0, 30.0), vec![]);
    clipped.clip = Some(Rect::new(20.0, 20.0, 10.0, 30.0));
    let nodes = vec![
        node(r, Role::Window, Rect::new(0.0, 0.0, 400.0, 300.0), vec![g]),
        node(
            g,
            Role::Group,
            Rect::new(10.0, 10.0, 200.0, 100.0),
            vec![b, c],
        ),
        node(b, Role::Button, Rect::new(15.0, 15.0, 80.0, 40.0), vec![]),
        clipped,
    ];
    let snap = build_snapshot(r, nodes, false);
    assert_eq!(hit(&snap, Point::new(25.0, 30.0)), Some(c));
    assert_eq!(hit(&snap, Point::new(45.0, 30.0)), Some(b));
    assert_eq!(hit(&snap, Point::new(150.0, 80.0)), Some(g));
    assert_eq!(hit(&snap, Point::new(350.0, 250.0)), None);
    assert_eq!(hit(&snap, Point::new(f32::NAN, 30.0)), None);
}

#[test]
fn hit_skips_inaccessible_modal_background_and_returns_none_when_locked() {
    let (r, bg, modal) = (NodeId::next(), NodeId::next(), NodeId::next());
    let mut bg_node = node(bg, Role::Button, Rect::new(10.0, 10.0, 100.0, 40.0), vec![]);
    bg_node.states = States::INACCESSIBLE;
    let mut modal_node = node(
        modal,
        Role::Dialog,
        Rect::new(150.0, 10.0, 100.0, 40.0),
        vec![],
    );
    modal_node.states = States::MODAL;
    let root_node = node(
        r,
        Role::Window,
        Rect::new(0.0, 0.0, 400.0, 300.0),
        vec![bg, modal],
    );
    let open = build_snapshot(
        r,
        vec![root_node.clone(), bg_node.clone(), modal_node.clone()],
        false,
    );
    assert_eq!(hit(&open, Point::new(20.0, 20.0)), None);
    assert_eq!(hit(&open, Point::new(160.0, 20.0)), Some(modal));

    let locked = build_snapshot(r, vec![root_node, bg_node, modal_node], true);
    assert_eq!(hit(&locked, Point::new(160.0, 20.0)), None);
}

#[test]
fn hit_prunes_descendants_of_inaccessible_and_clipped_containers() {
    let [r, hb, hk, cb, ck] = [(); 5].map(|()| NodeId::next());
    let mut hp = node(hb, Role::Group, Rect::new(0.0, 0.0, 100.0, 100.0), vec![hk]);
    hp.states = States::INACCESSIBLE;
    let hc = node(hk, Role::Button, Rect::new(10.0, 10.0, 40.0, 40.0), vec![]);
    let mut cp = node(
        cb,
        Role::Group,
        Rect::new(120.0, 0.0, 100.0, 100.0),
        vec![ck],
    );
    cp.clip = Some(Rect::new(120.0, 0.0, 20.0, 100.0));
    let cc = node(ck, Role::Button, Rect::new(150.0, 10.0, 40.0, 40.0), vec![]);
    let root = node(
        r,
        Role::Window,
        Rect::new(0.0, 0.0, 400.0, 300.0),
        vec![hb, cb],
    );
    let snap = build_snapshot(r, vec![root, hp, hc, cp, cc], false);
    assert_eq!(hit(&snap, Point::new(20.0, 20.0)), None);
    assert_eq!(hit(&snap, Point::new(160.0, 20.0)), None);
}

#[test]
fn hit_respects_root_clip() {
    let (r, cb) = (NodeId::next(), NodeId::next());
    let mut clipped_root = node(r, Role::Window, Rect::new(0.0, 0.0, 400.0, 300.0), vec![cb]);
    clipped_root.clip = Some(Rect::new(0.0, 0.0, 100.0, 100.0));
    let btn = node(cb, Role::Button, Rect::new(150.0, 10.0, 40.0, 40.0), vec![]);
    let snap = build_snapshot(r, vec![clipped_root, btn], false);
    assert_eq!(hit(&snap, Point::new(160.0, 20.0)), None);
}
