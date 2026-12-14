//! This module diffs exposed accessibility state to build accurate, deduplicated notifications.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};

use ofw_ui::{A11yEvent, A11ySnapshot, NodeId, Rect, Role, SortDirection};

use crate::a11y::notify_sel::ContainerSelections;
use crate::a11y::tree::{effective_focus, EffectiveTree};
use crate::a11y::value::{dedup_posts, live_visible, push_node, push_selection, states_set_value};

#[path = "notify_value.rs"]
mod value_diff;

use value_diff::{value_key, ValueKey};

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
    containers: ContainerSelections,
    visible: BTreeSet<NodeId>,
    parents: BTreeMap<NodeId, Option<NodeId>>,
    bounds: BTreeMap<NodeId, Rect>,
    clips: BTreeMap<NodeId, Option<Rect>>,
    sorts: BTreeMap<NodeId, Option<SortDirection>>,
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
            parents: tree.parent_map(),
            ..PrevA11yState::default()
        };
        for &id in &visible {
            let Some(node) = snapshot.node(id) else {
                continue;
            };
            state.values.insert(id, value_key(node));
            state.bounds.insert(id, node.bounds);
            state.clips.insert(id, node.clip);
            state.sorts.insert(id, node.table_info.and_then(|t| t.sort));
            state.containers.record_node(snapshot, tree, node);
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
        self.plan_focus_post(events, &next, was_locked, &mut posts);
        self.plan_event_posts(events, snapshot, &tree, &next, &mut posts);
        if self.initialized {
            self.containers.diff_posts(&next.containers, &mut posts);
            self.push_value_diffs(snapshot, &tree, &next, &mut posts);
        }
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
        let (layout_changed, changed) = self.collect_layout_changes(next);
        if was_locked || coalesce_state || layout_changed {
            posts.push(PlannedPost {
                target: PostTarget::View,
                name: AX_LAYOUT_CHANGED,
                user_info_nodes: changed,
            });
        }
    }

    fn collect_layout_changes(&self, next: &PrevA11yState) -> (bool, Vec<NodeId>) {
        if !self.initialized {
            return (false, Vec::new());
        }
        let mut changed = self.changed_nodes(next);
        for &removed in self.visible.difference(&next.visible) {
            if let Some(pid) = self.parents.get(&removed).copied().flatten() {
                if next.visible.contains(&pid) {
                    changed.insert(pid);
                }
            }
        }
        let layout_changed = !changed.is_empty() || self.visible != next.visible;
        (layout_changed, changed.into_iter().collect())
    }

    /// `changed_nodes` lists the nodes that are new to the tree or changed bounds, parent, clip or
    /// sort direction. A column header exposes no value, so its sort change posts here.
    fn changed_nodes(&self, next: &PrevA11yState) -> BTreeSet<NodeId> {
        let moved = |id: &NodeId, rect: &Rect| {
            !self.visible.contains(id)
                || self.bounds.get(id).is_some_and(|prev| prev != rect)
                || self.parents.get(id) != next.parents.get(id)
                || self.clips.get(id) != next.clips.get(id)
                || self.sorts.get(id) != next.sorts.get(id)
        };
        let ids = next.bounds.iter().filter(|(id, rect)| moved(id, rect));
        ids.map(|(&id, _)| id).collect()
    }

    fn plan_focus_post(
        &self,
        events: &[A11yEvent],
        next: &PrevA11yState,
        was_locked: bool,
        posts: &mut Vec<PlannedPost>,
    ) {
        let had_focus_ev = events.iter().any(|ev| {
            matches!(
                ev,
                A11yEvent::FocusChanged(_) | A11yEvent::ActiveDescendantChanged { .. }
            )
        });
        // After a lock, every element VoiceOver held is gone, so the focus is always re-announced,
        // on the application when nothing has focus.
        let changed = if self.initialized {
            next.focus != self.focus
        } else {
            had_focus_ev || was_locked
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
        posts: &mut Vec<PlannedPost>,
    ) {
        // State changes always diff the exposed value: a modal burst of background controls
        // leaving the tree posts nothing, while a control whose value changed still posts.
        for ev in events {
            match ev {
                A11yEvent::Destroyed(_)
                | A11yEvent::Announcement(_)
                | A11yEvent::FocusChanged(_)
                | A11yEvent::ActiveDescendantChanged { .. } => {}
                // With no baseline, only states that set the value imply a value change.
                A11yEvent::StateChanged(id)
                    if !self.initialized && !states_set_value(snapshot, *id) => {}
                A11yEvent::ValueChanged(id) | A11yEvent::StateChanged(id) => {
                    self.push_value_change(*id, snapshot, tree, next, posts);
                }
                A11yEvent::Reordered(id) => self.push_reordered(*id, snapshot, tree, next, posts),
                A11yEvent::SelectionChanged(id) => {
                    self.push_selection_event(*id, snapshot, tree, next, posts);
                }
                _ => self.push_mapped_diffed(ev, snapshot, tree, next, posts),
            }
        }
    }

    /// `push_selection_event` plans a queued selection change. Once a baseline exists, a container
    /// new to the tree with nothing selected, as a selection made and undone before this sync
    /// leaves, posts nothing. The first sync, after unlock for example, keeps every queued event.
    fn push_selection_event(
        &self,
        id: NodeId,
        snapshot: &A11ySnapshot,
        tree: &EffectiveTree,
        next: &PrevA11yState,
        posts: &mut Vec<PlannedPost>,
    ) {
        let mut planned = Vec::new();
        push_selection(id, snapshot, tree, &mut planned);
        let enters_empty =
            |post: &PlannedPost| self.containers.enters_empty(&next.containers, post);
        planned.retain(|post| !(self.initialized && enters_empty(post)));
        posts.append(&mut planned);
    }

    fn push_reordered(
        &self,
        id: NodeId,
        snapshot: &A11ySnapshot,
        tree: &EffectiveTree,
        next: &PrevA11yState,
        posts: &mut Vec<PlannedPost>,
    ) {
        if id != snapshot.root && !tree.contains(id) {
            return;
        }
        let Some(node) = live_visible(snapshot, id) else {
            return;
        };
        if node.role == Role::Table {
            let changed = !self.initialized
                || self.containers.table_rows.get(&id) != next.containers.table_rows.get(&id);
            if changed {
                push_node(id, snapshot.root, AX_ROW_COUNT_CHANGED, posts);
            }
        }
        push_node(id, snapshot.root, AX_LAYOUT_CHANGED, posts);
    }
}
