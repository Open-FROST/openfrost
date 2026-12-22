//! Unit tests for notifications whose meaning depends on the role: the value a column header
//! exposes, a radio button's Boolean value, and which table parts a selection notice may name.

use super::fixtures::{node_with, range, snap_with, table_part};
use crate::a11y::notify_state::{PlannedPost, PostTarget, PrevA11yState};
use crate::a11y::value::is_child_selected;
use ofw_ui::{A11yEvent, A11yNode, A11ySnapshot, A11yValue, NodeId, Role, SortDirection, States};

/// `header_snapshot` publishes a window holding one column header with `value` and `sort`.
fn header_snapshot(
    (r, hdr): (NodeId, NodeId),
    value: Option<A11yValue>,
    sort: Option<SortDirection>,
) -> A11ySnapshot {
    let mut hdr_n = node_with(hdr, Role::ColumnHeader, "Amount", vec![]);
    let mut info = table_part(1, 1, None, Some(0));
    (info.sort, hdr_n.value) = (sort, value);
    hdr_n.table_info = Some(info);
    let window = node_with(r, Role::Window, "W", vec![hdr]);
    snap_with(r, vec![window, hdr_n], None)
}

#[test]
fn a_header_posts_its_description_and_limit_changes_but_not_a_sort_change() {
    let ids = (NodeId::next(), NodeId::next());
    let mut prev = PrevA11yState::default();
    let first = header_snapshot(ids, Some(A11yValue::int(3, "3")), None);
    let _ = prev.plan_posts(&[], &first, false, false);
    let (sorted, queued) = (
        Some(SortDirection::Ascending),
        [A11yEvent::ValueChanged(ids.1)],
    );
    let steps = [
        (Some(A11yValue::int(4, "4")), None, &[][..], true),
        (range(None, (0.0, 9.0), "4"), None, &[][..], true),
        (range(None, (0.0, 5.0), "4"), None, &[][..], true),
        (range(None, (0.0, 5.0), "4"), sorted, &queued[..], false),
    ];
    for (value, sort, events, posts_value) in steps {
        let posts = prev.plan_posts(events, &header_snapshot(ids, value, sort), false, false);
        let posted = posts.iter().any(|p| p.name == "AXValueChanged");
        assert_eq!(posted, posts_value);
    }
}

#[test]
fn a_boolean_radio_value_selects_the_radio_in_its_group() {
    let [r, grp, radio] = [(); 3].map(|()| NodeId::next());
    let with = |on: bool| {
        let mut radio_n = node_with(radio, Role::RadioButton, "Fast", vec![]);
        radio_n.value = Some(A11yValue::Bool(on));
        let group = node_with(grp, Role::Group, "Speed", vec![radio]);
        snap_with(
            r,
            vec![node_with(r, Role::Window, "W", vec![grp]), group, radio_n],
            None,
        )
    };
    let mut prev = PrevA11yState::default();
    let _ = prev.plan_posts(&[], &with(false), false, false);
    let on = with(true);
    assert!(is_child_selected(on.node(radio).expect("radio")));
    let posts = prev.plan_posts(&[], &on, false, false);
    let names_group = |p: &PlannedPost| p.target == PostTarget::Node(grp);
    let selection = |p: &&PlannedPost| p.name == "AXSelectedChildrenChanged";
    assert!(posts.iter().filter(selection).any(names_group));
}

/// `StrayParts` names a one-row table's nodes: its data row and cell, and a row header and a
/// header row that sit directly under the table, outside every data row.
struct StrayParts {
    tbl: NodeId,
    row: NodeId,
    cell: NodeId,
    hdr: NodeId,
    hrow: NodeId,
    ids: [NodeId; 3],
}

impl StrayParts {
    fn new() -> StrayParts {
        let [tbl, row, cell, hdr, hrow] = [(); 5].map(|()| NodeId::next());
        let ids = [(); 3].map(|()| NodeId::next());
        StrayParts {
            tbl,
            row,
            cell,
            hdr,
            hrow,
            ids,
        }
    }

    /// `snapshot` publishes the table with `selected` marked selected.
    fn snapshot(&self, selected: &[NodeId]) -> A11ySnapshot {
        let [r, col, _] = self.ids;
        let part = |id, role, kids, at: (Option<usize>, Option<usize>)| {
            let mut n: A11yNode = node_with(id, role, "P", kids);
            n.table_info = Some(table_part(1, 1, at.0, at.1));
            n.states = if selected.contains(&id) {
                States::SELECTED
            } else {
                States::EMPTY
            };
            n
        };
        let nodes = vec![
            node_with(r, Role::Window, "W", vec![self.tbl]),
            part(
                self.tbl,
                Role::Table,
                vec![self.hrow, self.row, self.hdr],
                (None, None),
            ),
            part(self.hrow, Role::Row, vec![col], (Some(0), None)),
            part(col, Role::ColumnHeader, vec![], (None, Some(0))),
            part(self.row, Role::Row, vec![self.cell], (Some(0), None)),
            part(self.cell, Role::Cell, vec![], (Some(0), Some(0))),
            part(self.hdr, Role::RowHeader, vec![], (Some(0), None)),
        ];
        snap_with(r, nodes, None)
    }
}

#[test]
fn a_queued_selection_outside_the_data_rows_names_no_table() {
    let fx = StrayParts::new();
    let mut prev = PrevA11yState::default();
    let _ = prev.plan_posts(&[], &fx.snapshot(&[]), false, false);
    let queued = [fx.hdr, fx.hrow].map(A11yEvent::SelectionChanged);
    let on_table = |posts: &[PlannedPost], name: &str| {
        posts
            .iter()
            .any(|p| p.target == PostTarget::Node(fx.tbl) && p.name == name)
    };
    // The getters list only data rows and their cells, so neither change reaches them.
    for selected in [&[fx.hdr, fx.hrow][..], &[]] {
        let posts = prev.plan_posts(&queued, &fx.snapshot(selected), false, false);
        assert!(
            !posts.iter().any(|p| p.name.starts_with("AXSelected")),
            "{selected:?}"
        );
    }
    let parts = [fx.cell, fx.row].map(A11yEvent::SelectionChanged);
    let posts = prev.plan_posts(&parts, &fx.snapshot(&[]), false, false);
    assert!(
        on_table(&posts, "AXSelectedCellsChanged") && on_table(&posts, "AXSelectedRowsChanged")
    );
}

#[test]
fn a_rail_change_posts_on_navigation_even_without_queued_events() {
    let [root, rail, coins, signers] = [(); 4].map(|()| NodeId::next());
    let state = |current| {
        let mut first = node_with(coins, Role::Button, "Coins", vec![]);
        let mut second = node_with(signers, Role::Button, "Signers", vec![]);
        let on = if current == coins {
            &mut first
        } else {
            &mut second
        };
        on.states.insert(States::CURRENT | States::SELECTED);
        let nav = node_with(rail, Role::Navigation, "Sections", vec![coins, signers]);
        let window = node_with(root, Role::Window, "Wallet", vec![rail]);
        snap_with(root, vec![window, nav, first, second], None)
    };
    let mut prev = PrevA11yState::default();
    let _ = prev.plan_posts(&[], &state(coins), false, false);
    let posts = prev.plan_posts(&[], &state(signers), false, false);
    let on_rail = |p: &&PlannedPost| {
        p.name == "AXSelectedChildrenChanged" && p.target == PostTarget::Node(rail)
    };
    assert_eq!(posts.iter().filter(on_rail).count(), 1);
}

#[test]
fn a_nested_button_does_not_post_on_an_outer_rail() {
    let [root, rail, group, button] = [(); 4].map(|()| NodeId::next());
    let nodes = vec![
        node_with(root, Role::Window, "Wallet", vec![rail]),
        node_with(rail, Role::Navigation, "Sections", vec![group]),
        node_with(group, Role::Group, "Other", vec![button]),
        node_with(button, Role::Button, "Coins", vec![]),
    ];
    let snap = snap_with(root, nodes, None);
    let mut prev = PrevA11yState::default();
    let _ = prev.plan_posts(&[], &snap, false, false);
    let queued = [A11yEvent::SelectionChanged(button)];
    let posts = prev.plan_posts(&queued, &snap, false, false);
    assert!(
        !posts
            .iter()
            .any(|p| p.target == PostTarget::Node(rail) && p.name == "AXSelectedChildrenChanged"),
        "{posts:?}"
    );
}
