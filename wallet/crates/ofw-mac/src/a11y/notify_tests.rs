//! Unit tests for macOS `NSAccessibility` notification diffing, routing and protected-content retry.

use std::sync::atomic::AtomicBool;

use super::fixtures::{
    assert_valid, focused, list_and_table_snapshot, node_with, numeric_snapshot, pair_snapshot,
    snap_with, table_part, TableFixture,
};
use super::*;
use crate::a11y::notify_state::{PlannedPost, PostTarget, PrevA11yState};
use ofw_ui::{A11yEvent, A11yValue, NodeId, Role, SortDirection, States};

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
    snap.nodes[1].states.remove(States::FOCUSED);
    snap.nodes[2].states.insert(States::DISABLED);
    assert_valid(&snap);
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

#[test]
fn selection_retargets_list_item_cell_and_new_selected_table_row() {
    let fx = list_and_table_snapshot();
    let (mut snap, list, item, tbl, cell) = (fx.snap, fx.list, fx.item, fx.tbl, fx.cell);
    let mut prev = PrevA11yState::default();
    let _ = prev.plan_posts(&[], &snap, false, false);
    let r2 = NodeId::next();
    let mut r2_n = node_with(r2, Role::Row, "R2", vec![]);
    (r2_n.parent, r2_n.states) = (Some(tbl), States::SELECTED);
    r2_n.table_info = Some(table_part(10, 1, Some(1), None));
    snap.nodes[3].children = vec![fx.row, r2];
    snap.nodes.push(r2_n);
    assert_valid(&snap);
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
fn a_relation_that_owns_selected_cells_and_rows_posts_no_selection_change() {
    let [r, tbl, row, grp, cell, row2] = [(); 6].map(|()| NodeId::next());
    let part = |n: &mut ofw_ui::A11yNode, row, col, states| {
        (n.table_info, n.states) = (Some(table_part(2, 1, row, col)), states);
    };
    let mut nodes = vec![
        node_with(r, Role::Window, "W", vec![tbl, grp]),
        node_with(tbl, Role::Table, "T", vec![row]),
        node_with(row, Role::Row, "R1", vec![]),
        node_with(grp, Role::Group, "G", vec![cell, row2]),
        node_with(cell, Role::Cell, "C", vec![]),
        node_with(row2, Role::Row, "R2", vec![]),
    ];
    part(&mut nodes[1], None, None, States::EMPTY);
    part(&mut nodes[2], Some(0), None, States::EMPTY);
    nodes[3].states = States::INACCESSIBLE;
    part(&mut nodes[4], Some(0), Some(0), States::SELECTED);
    part(&mut nodes[5], Some(1), None, States::SELECTED);
    let mut snap = snap_with(r, nodes, None);
    let mut prev = PrevA11yState::default();
    let _ = prev.plan_posts(&[], &snap, false, false);
    // The getters list physical rows and cells, so an owns relation alone changes no selection.
    snap.nodes[1].relations.owns.push(row2);
    snap.nodes[2].relations.owns.push(cell);
    assert_valid(&snap);
    let posts = prev.plan_posts(&[], &snap, false, false);
    assert!(!posts.iter().any(|p| p.name.starts_with("AXSelected")));
}

#[test]
fn new_unselected_containers_post_no_selection_change() {
    let TableFixture {
        snap: full,
        item,
        cell,
        row,
        ..
    } = list_and_table_snapshot();
    let mut bare = full.clone();
    bare.nodes.truncate(1);
    bare.nodes[0].children.clear();
    let mut prev = PrevA11yState::default();
    let _ = prev.plan_posts(&[], &bare, false, false);
    // A selection made and undone before this sync leaves its events queued.
    let evs = [item, cell, row].map(A11yEvent::SelectionChanged);
    let posts = prev.plan_posts(&evs, &full, false, false);
    assert!(!posts.iter().any(|p| p.name.starts_with("AXSelected")));
}

#[test]
fn unlock_without_focus_tells_the_application() {
    let snap = list_and_table_snapshot().snap;
    let posts = PrevA11yState::default().plan_posts(&[], &snap, true, false);
    let app_focus = |p: &PlannedPost| p.target == PostTarget::Application;
    assert!(posts
        .iter()
        .any(|p| app_focus(p) && p.name == "AXFocusedUIElementChanged"));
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

#[test]
fn column_header_value_changed_is_suppressed_and_removal_notifies_parent_only() {
    let (r, grp, hdr, sib) = (
        NodeId::next(),
        NodeId::next(),
        NodeId::next(),
        NodeId::next(),
    );
    let mut hdr_n = node_with(hdr, Role::ColumnHeader, "Amount", vec![]);
    hdr_n.value = Some(ofw_ui::A11yValue::Text("asc".into()));
    hdr_n.table_info = Some(table_part(1, 1, None, Some(0)));
    let nodes = vec![
        node_with(r, Role::Window, "W", vec![grp, sib]),
        node_with(grp, Role::Group, "G", vec![hdr]),
        hdr_n,
        node_with(sib, Role::Button, "Other", vec![]),
    ];
    let mut snap = snap_with(r, nodes, None);
    let mut prev = PrevA11yState::default();
    let init = prev.plan_posts(&[A11yEvent::ValueChanged(hdr)], &snap, false, false);
    assert!(!init.iter().any(|p| p.name == "AXValueChanged"));
    snap.nodes[1].children.clear();
    snap.nodes.remove(2);
    let posts = prev.plan_posts(&[], &snap, false, false);
    let layout = posts
        .iter()
        .find(|p| p.target == PostTarget::View && p.name == "AXLayoutChanged")
        .unwrap();
    assert_eq!(layout.user_info_nodes, vec![grp]);
}

#[test]
fn sort_direction_change_names_the_header_in_a_layout_change() {
    let (r, hdr) = (NodeId::next(), NodeId::next());
    let mut hdr_n = node_with(hdr, Role::ColumnHeader, "Amount", vec![]);
    let mut info = table_part(1, 1, None, Some(0));
    info.sort = Some(SortDirection::Ascending);
    hdr_n.table_info = Some(info);
    let root_n = node_with(r, Role::Window, "W", vec![hdr]);
    let mut snap = snap_with(r, vec![root_n, hdr_n], None);
    let mut prev = PrevA11yState::default();
    let _ = prev.plan_posts(&[], &snap, false, false);
    info.sort = Some(SortDirection::Descending);
    snap.nodes[1].table_info = Some(info);
    let posts = prev.plan_posts(&[A11yEvent::ValueChanged(hdr)], &snap, false, false);
    assert!(!posts.iter().any(|p| p.name == "AXValueChanged"));
    let layout = posts.iter().find(|p| p.name == "AXLayoutChanged");
    assert_eq!(layout.map(|p| p.user_info_nodes.clone()), Some(vec![hdr]));
}

#[test]
fn a_readable_number_on_a_plain_role_posts_its_description_change() {
    let (root, group) = (NodeId::next(), NodeId::next());
    let text = Some(A11yValue::Text("3 responses".into()));
    let number = Some(A11yValue::int(3, "3 responses"));
    let group_with = |value| numeric_snapshot(root, group, Role::Group, value);
    let mut prev = PrevA11yState::default();
    let _ = prev.plan_posts(&[], &group_with(text.clone()), false, false);
    let changed = [A11yEvent::ValueChanged(group)];
    for value in [number, text] {
        let posts = prev.plan_posts(&changed, &group_with(value), false, false);
        assert!(posts.iter().any(|p| p.name == "AXValueChanged"));
    }
}

#[test]
fn first_sync_posts_a_queued_value_removal() {
    let (root, group) = (NodeId::next(), NodeId::next());
    let snap = numeric_snapshot(root, group, Role::Group, None);
    let changed = [A11yEvent::ValueChanged(group)];
    let posts = PrevA11yState::default().plan_posts(&changed, &snap, false, false);
    assert!(posts.iter().any(|p| p.name == "AXValueChanged"));
}

#[test]
fn menu_group_selections_and_unlock_restore_layout_and_focus() {
    let (r, menu, mi) = (NodeId::next(), NodeId::next(), NodeId::next());
    let (grp, rb) = (NodeId::next(), NodeId::next());
    let mut rb_n = focused(node_with(rb, Role::RadioButton, "Signet", vec![]));
    rb_n.states.insert(States::CHECKED);
    let nodes = vec![
        node_with(r, Role::Window, "W", vec![menu, grp]),
        node_with(menu, Role::Menu, "M", vec![mi]),
        node_with(mi, Role::MenuItem, "Send", vec![]),
        node_with(grp, Role::Group, "Net", vec![rb]),
        rb_n,
    ];
    let snap = snap_with(r, nodes, Some(rb));
    let mut prev = PrevA11yState::default();
    let evs = [
        A11yEvent::SelectionChanged(mi),
        A11yEvent::SelectionChanged(rb),
    ];
    let posts = prev.plan_posts(&evs, &snap, true, false);
    let has = |t: PostTarget, n: &str| posts.iter().any(|p| p.target == t && p.name == n);
    assert!(has(PostTarget::View, "AXLayoutChanged"));
    assert!(has(PostTarget::Node(rb), "AXFocusedUIElementChanged"));
    assert!(has(PostTarget::Node(menu), "AXSelectedChildrenChanged"));
    assert!(has(PostTarget::Node(grp), "AXSelectedChildrenChanged"));
}
