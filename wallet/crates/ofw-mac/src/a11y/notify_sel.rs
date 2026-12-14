//! This module snapshots and diffs container selection state for accessibility notifications.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};

use ofw_ui::{A11yNode, A11ySnapshot, NodeId, Role, States};

use crate::a11y::notify_state::{PlannedPost, PostTarget};
use crate::a11y::tree::{is_data_row_in_table, EffectiveTree};
use crate::a11y::value::{
    is_child_selected, AX_SELECTED_CELLS_CHANGED, AX_SELECTED_CHILDREN_CHANGED,
    AX_SELECTED_ROWS_CHANGED,
};

/// `ContainerSelections` records logical row counts and selected sets for container diffing.
#[derive(Default)]
pub(crate) struct ContainerSelections {
    pub(crate) table_rows: BTreeMap<NodeId, usize>,
    selected_rows: BTreeMap<NodeId, BTreeSet<NodeId>>,
    selected_cells: BTreeMap<NodeId, BTreeSet<NodeId>>,
    selected_children: BTreeMap<NodeId, BTreeSet<NodeId>>,
}

impl ContainerSelections {
    pub(crate) fn record_node(
        &mut self,
        snapshot: &A11ySnapshot,
        tree: &EffectiveTree,
        node: &A11yNode,
    ) {
        if node.role == Role::Table {
            self.record_table(snapshot, tree, node);
        } else if matches!(node.role, Role::List | Role::Menu | Role::Group) {
            let sel = tree
                .children_of(node.id)
                .iter()
                .copied()
                .filter(|&cid| snapshot.node(cid).is_some_and(is_child_selected))
                .collect();
            self.selected_children.insert(node.id, sel);
        }
    }

    pub(crate) fn diff_posts(&self, next: &ContainerSelections, posts: &mut Vec<PlannedPost>) {
        push_map_diff(
            &self.selected_rows,
            &next.selected_rows,
            AX_SELECTED_ROWS_CHANGED,
            posts,
        );
        push_map_diff(
            &self.selected_cells,
            &next.selected_cells,
            AX_SELECTED_CELLS_CHANGED,
            posts,
        );
        push_map_diff(
            &self.selected_children,
            &next.selected_children,
            AX_SELECTED_CHILDREN_CHANGED,
            posts,
        );
    }

    /// `enters_empty` reports whether `post` names a container new since `self` whose selection in
    /// `next` is empty, so it has no selection change to announce.
    pub(crate) fn enters_empty(&self, next: &ContainerSelections, post: &PlannedPost) -> bool {
        let PostTarget::Node(id) = post.target else {
            return false;
        };
        let (prev, now) = match post.name {
            AX_SELECTED_ROWS_CHANGED => (&self.selected_rows, &next.selected_rows),
            AX_SELECTED_CELLS_CHANGED => (&self.selected_cells, &next.selected_cells),
            _ => (&self.selected_children, &next.selected_children),
        };
        !prev.contains_key(&id) && now.get(&id).is_some_and(BTreeSet::is_empty)
    }

    fn record_table(&mut self, snapshot: &A11ySnapshot, tree: &EffectiveTree, node: &A11yNode) {
        if let Some(info) = node.table_info {
            self.table_rows.insert(node.id, info.rows);
        }
        let (mut rows, mut cells) = (BTreeSet::new(), BTreeSet::new());
        for &rid in tree.children_of(node.id) {
            if snapshot
                .node(rid)
                .is_some_and(|r| is_data_row_in_table(snapshot, node, r))
            {
                collect_row_selection(snapshot, tree, rid, &mut rows, &mut cells);
            }
        }
        self.selected_rows.insert(node.id, rows);
        self.selected_cells.insert(node.id, cells);
    }
}

fn collect_row_selection(
    snapshot: &A11ySnapshot,
    tree: &EffectiveTree,
    rid: NodeId,
    rows: &mut BTreeSet<NodeId>,
    cells: &mut BTreeSet<NodeId>,
) {
    if snapshot
        .node(rid)
        .is_some_and(|r| r.states.contains(States::SELECTED))
    {
        rows.insert(rid);
    }
    for &cid in tree.children_of(rid) {
        let sel = snapshot.node(cid).is_some_and(|c| {
            matches!(c.role, Role::Cell | Role::RowHeader) && c.states.contains(States::SELECTED)
        });
        if sel {
            cells.insert(cid);
        }
    }
}

fn push_map_diff(
    prev: &BTreeMap<NodeId, BTreeSet<NodeId>>,
    next: &BTreeMap<NodeId, BTreeSet<NodeId>>,
    name: &'static str,
    posts: &mut Vec<PlannedPost>,
) {
    for (&cid, set) in next {
        // A container new to the tree had no selection before, so only a nonempty set changed.
        if prev.get(&cid).map_or(!set.is_empty(), |old| old != set) {
            posts.push(PlannedPost::simple(PostTarget::Node(cid), name));
        }
    }
}
