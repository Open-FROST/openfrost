//! This module diffs exposed accessibility state to build accurate, deduplicated notifications.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};

use ofw_ui::{A11yEvent, A11yNode, A11ySnapshot, NodeId, Rect, Role, States};

use crate::a11y::tree::{effective_focus, is_data_row_in_table, EffectiveTree};
use crate::a11y::value::{
    dedup_posts, live_visible, push_mapped_event, push_node, push_selection, value_key, ValueKey,
    AX_SELECTED_CHILDREN_CHANGED, AX_SELECTED_ROWS_CHANGED, AX_VALUE_CHANGED,
};

const AX_FOCUSED_CHANGED: &str = "AXFocusedUIElementChanged";
const AX_LAYOUT_CHANGED: &str = "AXLayoutChanged";
const AX_ROW_COUNT_CHANGED: &str = "AXRowCountChanged";

/// `PostTarget` names a notification target resolved outside `STATE` before posting.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum PostTarget {
    View,
    Application,
    Node(NodeId),
}

/// `PlannedPost` pairs a logical target with a macOS `AX` notification name and optional elements.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PlannedPost {
    pub(crate) target: PostTarget,
    pub(crate) name: &'static str,
    pub(crate) user_info_nodes: Vec<NodeId>,
}

impl PlannedPost {
    pub(crate) fn simple(target: PostTarget, name: &'static str) -> PlannedPost {
        PlannedPost {
            target,
            name,
            user_info_nodes: Vec::new(),
        }
    }
}

/// `PrevA11yState` tracks the previous exposed accessibility snapshot for bridge notification diffs.
#[derive(Default)]
pub(crate) struct PrevA11yState {
    initialized: bool,
    focus: Option<NodeId>,
    values: BTreeMap<NodeId, Option<ValueKey>>,
    table_rows: BTreeMap<NodeId, usize>,
    selected_rows: BTreeMap<NodeId, BTreeSet<NodeId>>,
    selected_children: BTreeMap<NodeId, BTreeSet<NodeId>>,
    visible: BTreeSet<NodeId>,
    bounds: BTreeMap<NodeId, Rect>,
}

impl PrevA11yState {
    pub(crate) fn clear(&mut self) {
        *self = PrevA11yState::default();
    }

    pub(crate) fn capture(snapshot: &A11ySnapshot, tree: &EffectiveTree) -> PrevA11yState {
        let visible = tree.visible_ids();
        let mut state = PrevA11yState {
            initialized: true,
            focus: effective_focus(snapshot),
            ..PrevA11yState::default()
        };
        for &id in &visible {
            let Some(node) = snapshot.node(id) else {
                continue;
            };
            state.values.insert(id, value_key(node));
            state.bounds.insert(id, node.bounds);
            capture_container_state(snapshot, tree, node, &mut state);
        }
        state.visible = visible;
        state
    }

    pub(crate) fn plan_posts(
        &mut self,
        events: &[A11yEvent],
        snapshot: &A11ySnapshot,
        was_locked: bool,
        coalesce_state: bool,
    ) -> Vec<PlannedPost> {
        let tree = EffectiveTree::build(snapshot);
        let next = PrevA11yState::capture(snapshot, &tree);
        let mut posts = Vec::new();
        self.plan_layout_post(&next, was_locked, coalesce_state, &mut posts);
        self.plan_focus_post(events, &next, &mut posts);
        self.plan_event_posts(events, snapshot, &tree, &next, coalesce_state, &mut posts);
        self.plan_selection_diffs(&next, &mut posts);
        *self = next;
        dedup_posts(posts)
    }

    fn plan_layout_post(
        &self,
        next: &PrevA11yState,
        was_locked: bool,
        coalesce_state: bool,
        posts: &mut Vec<PlannedPost>,
    ) {
        let changed = self.collect_layout_changes(next);
        if was_locked || coalesce_state || !changed.is_empty() {
            posts.push(PlannedPost {
                target: PostTarget::View,
                name: AX_LAYOUT_CHANGED,
                user_info_nodes: changed,
            });
        }
    }

    fn collect_layout_changes(&self, next: &PrevA11yState) -> Vec<NodeId> {
        if !self.initialized {
            return Vec::new();
        }
        let mut changed = Vec::new();
        for (&id, &rect) in &next.bounds {
            let vis_changed = !self.visible.contains(&id);
            let rect_changed = self.bounds.get(&id).is_some_and(|prev| *prev != rect);
            if vis_changed || rect_changed {
                changed.push(id);
            }
        }
        if changed.is_empty() && self.visible != next.visible {
            changed.extend(next.visible.iter().copied().take(8));
        }
        changed
    }

    fn plan_focus_post(
        &self,
        events: &[A11yEvent],
        next: &PrevA11yState,
        posts: &mut Vec<PlannedPost>,
    ) {
        let had_focus_ev = events.iter().any(|ev| {
            matches!(
                ev,
                A11yEvent::FocusChanged(_) | A11yEvent::ActiveDescendantChanged { .. }
            )
        });
        let changed = if self.initialized {
            next.focus != self.focus
        } else {
            had_focus_ev
        };
        if !changed {
            return;
        }
        let target = next.focus.map_or(PostTarget::Application, PostTarget::Node);
        posts.push(PlannedPost::simple(target, AX_FOCUSED_CHANGED));
    }

    fn plan_event_posts(
        &self,
        events: &[A11yEvent],
        snapshot: &A11ySnapshot,
        tree: &EffectiveTree,
        next: &PrevA11yState,
        coalesce_state: bool,
        posts: &mut Vec<PlannedPost>,
    ) {
        for ev in events {
            match ev {
                A11yEvent::Destroyed(_)
                | A11yEvent::Announcement(_)
                | A11yEvent::FocusChanged(_)
                | A11yEvent::ActiveDescendantChanged { .. } => {}
                A11yEvent::StateChanged(id) if !coalesce_state => {
                    self.push_state_change(*id, snapshot, next, posts);
                }
                A11yEvent::StateChanged(_) => {}
                A11yEvent::Reordered(id) => self.push_reordered(*id, snapshot, next, posts),
                A11yEvent::SelectionChanged(id) => push_selection(*id, snapshot, tree, posts),
                _ => push_mapped_event(ev, snapshot, posts),
            }
        }
    }

    fn push_state_change(
        &self,
        id: NodeId,
        snapshot: &A11ySnapshot,
        next: &PrevA11yState,
        posts: &mut Vec<PlannedPost>,
    ) {
        let Some(node) = live_visible(snapshot, id) else {
            return;
        };
        if node.role == Role::SecureTextField {
            return;
        }
        let changed = if self.initialized {
            self.values.get(&id) != next.values.get(&id)
        } else {
            next.values.get(&id).is_some_and(Option::is_some)
        };
        if changed {
            push_node(id, snapshot.root, AX_VALUE_CHANGED, posts);
        }
    }

    fn push_reordered(
        &self,
        id: NodeId,
        snapshot: &A11ySnapshot,
        next: &PrevA11yState,
        posts: &mut Vec<PlannedPost>,
    ) {
        let Some(node) = live_visible(snapshot, id) else {
            return;
        };
        if node.role == Role::Table {
            let changed = !self.initialized || self.table_rows.get(&id) != next.table_rows.get(&id);
            if changed {
                push_node(id, snapshot.root, AX_ROW_COUNT_CHANGED, posts);
            }
        }
        push_node(id, snapshot.root, AX_LAYOUT_CHANGED, posts);
    }

    fn plan_selection_diffs(&self, next: &PrevA11yState, posts: &mut Vec<PlannedPost>) {
        if !self.initialized {
            return;
        }
        for (&tid, set) in &next.selected_rows {
            if self.selected_rows.get(&tid) != Some(set) {
                posts.push(PlannedPost::simple(
                    PostTarget::Node(tid),
                    AX_SELECTED_ROWS_CHANGED,
                ));
            }
        }
        for (&lid, set) in &next.selected_children {
            if self.selected_children.get(&lid) != Some(set) {
                posts.push(PlannedPost::simple(
                    PostTarget::Node(lid),
                    AX_SELECTED_CHILDREN_CHANGED,
                ));
            }
        }
    }
}

fn capture_container_state(
    snapshot: &A11ySnapshot,
    tree: &EffectiveTree,
    node: &A11yNode,
    state: &mut PrevA11yState,
) {
    if node.role == Role::Table {
        if let Some(info) = node.table_info {
            state.table_rows.insert(node.id, info.rows);
        }
        let sel = selected_set(tree.children_of(node.id), |cid| {
            snapshot.node(cid).is_some_and(|c| {
                is_data_row_in_table(snapshot, node, c) && c.states.contains(States::SELECTED)
            })
        });
        state.selected_rows.insert(node.id, sel);
    } else if node.role == Role::List {
        let sel = selected_set(tree.children_of(node.id), |cid| {
            snapshot
                .node(cid)
                .is_some_and(|c| c.states.contains(States::SELECTED))
        });
        state.selected_children.insert(node.id, sel);
    }
}

fn selected_set(ids: &[NodeId], pred: impl Fn(NodeId) -> bool) -> BTreeSet<NodeId> {
    ids.iter().copied().filter(|&id| pred(id)).collect()
}
