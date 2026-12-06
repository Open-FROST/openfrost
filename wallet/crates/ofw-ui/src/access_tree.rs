//! This module defines [`A11yEvent`], [`A11yError`], [`A11yBuilder`] and readable snapshot dumps.

use std::collections::BTreeSet;
use std::fmt::{self, Write};

use crate::access::{A11yNode, A11ySnapshot};
use crate::access_id::{A11yKey, NodeId, NodeIdMap};
use crate::access_meta::Announcement;
use crate::geometry::{Point, Rect, Size};

const DUMP_INDENT: usize = 2;

/// `A11yEvent` records a semantic change emitted between two accessibility snapshot revisions. Its
/// debug form prints `..` in place of inserted, composed and committed text.
#[derive(Clone, PartialEq, Eq)]
pub enum A11yEvent {
    /// Keyboard focus moved onto a node.
    FocusChanged(NodeId),
    /// A composite container updated its active descendant.
    ActiveDescendantChanged {
        /// This identifier names the container holding keyboard focus.
        container: NodeId,
        /// This optional identifier names the newly active descendant.
        active: Option<NodeId>,
    },
    /// A node's accessible name changed.
    NameChanged(NodeId),
    /// A node's accessible value changed.
    ValueChanged(NodeId),
    /// One or more state flags changed on a node.
    StateChanged(NodeId),
    /// A node's selection state changed.
    SelectionChanged(NodeId),
    /// A new node entered the tree.
    Created(NodeId),
    /// A node left the tree and awaits bridge release.
    Destroyed(NodeId),
    /// A container's surviving children changed order.
    Reordered(NodeId),
    /// A text node inserted, replaced or deleted characters in Unicode scalar indices.
    TextChanged {
        /// This identifier names the node whose text changed.
        id: NodeId,
        /// This pair gives the replaced range in the previous text, in Unicode scalar offsets.
        range: (usize, usize),
        /// This string holds the inserted text replacing `range`.
        inserted: String,
    },
    /// A text node moved its caret.
    CaretChanged {
        /// This identifier names the text node whose caret moved.
        id: NodeId,
        /// This offset gives the new caret position in Unicode scalar values.
        caret: usize,
    },
    /// A text node changed its selected text range.
    SelectionTextChanged {
        /// This identifier names the text node whose selection changed.
        id: NodeId,
        /// This pair gives the new selection range in Unicode scalar offsets.
        selection: (usize, usize),
    },
    /// An input method updated active composition text.
    CompositionUpdated {
        /// This identifier names the text node undergoing composition.
        id: NodeId,
        /// This pair gives the active marked range in Unicode scalar offsets.
        range: (usize, usize),
        /// This string holds the provisional composition text.
        text: String,
    },
    /// An input method committed finished text.
    CompositionCommitted {
        /// This identifier names the text node receiving the commit.
        id: NodeId,
        /// This string holds the committed text.
        text: String,
    },
    /// A collapsible row expanded.
    RowExpanded(NodeId),
    /// A collapsible row collapsed.
    RowCollapsed(NodeId),
    /// A live region or wallet action emitted a spoken announcement.
    Announcement(Announcement),
}

impl A11yEvent {
    /// `core_derived` reports whether only the core may emit this event. Lifecycle and focus
    /// events follow from the published tree, and a widget that claims one would make the bridge
    /// release a live element or announce focus that never moved.
    pub(crate) fn core_derived(&self) -> bool {
        matches!(
            self,
            A11yEvent::Created(_)
                | A11yEvent::Destroyed(_)
                | A11yEvent::FocusChanged(_)
                | A11yEvent::ActiveDescendantChanged { .. }
        )
    }

    /// `remap_ids` rewrites every node id the event names, so a widget's own id reaches the bridge
    /// as the id its node carries in the snapshot.
    pub(crate) fn remap_ids(&mut self, map: impl Fn(NodeId) -> NodeId) {
        match self {
            A11yEvent::FocusChanged(id)
            | A11yEvent::NameChanged(id)
            | A11yEvent::ValueChanged(id)
            | A11yEvent::StateChanged(id)
            | A11yEvent::SelectionChanged(id)
            | A11yEvent::Created(id)
            | A11yEvent::Destroyed(id)
            | A11yEvent::Reordered(id)
            | A11yEvent::RowExpanded(id)
            | A11yEvent::RowCollapsed(id)
            | A11yEvent::TextChanged { id, .. }
            | A11yEvent::CaretChanged { id, .. }
            | A11yEvent::SelectionTextChanged { id, .. }
            | A11yEvent::CompositionUpdated { id, .. }
            | A11yEvent::CompositionCommitted { id, .. } => *id = map(*id),
            A11yEvent::ActiveDescendantChanged { container, active } => {
                *container = map(*container);
                *active = active.map(&map);
            }
            A11yEvent::Announcement(_) => {}
        }
    }
}

/// `A11yError` describes a broken structural invariant inside an [`A11ySnapshot`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct A11yError {
    /// This string describes the violated structural invariant.
    pub message: String,
}

impl A11yError {
    pub(crate) fn new(message: impl Into<String>) -> A11yError {
        A11yError {
            message: message.into(),
        }
    }
}

impl fmt::Display for A11yError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for A11yError {}

/// `A11yBuilder` collects semantic nodes in reading order during a tree build.
pub struct A11yBuilder<'a> {
    id_map: &'a mut NodeIdMap,
    nodes: Vec<A11yNode>,
    parent_stack: Vec<NodeId>,
    origin: Point,
    clip_stack: Vec<Rect>,
}

impl<'a> A11yBuilder<'a> {
    pub(crate) fn new(id_map: &'a mut NodeIdMap) -> A11yBuilder<'a> {
        A11yBuilder {
            id_map,
            nodes: Vec::new(),
            parent_stack: Vec::new(),
            origin: Point::ZERO,
            clip_stack: Vec::new(),
        }
    }

    /// `id_for_key` returns the persistent [`NodeId`] mapped to `key`.
    pub fn id_for_key(&mut self, key: A11yKey) -> NodeId {
        self.id_map.id_for_key(key)
    }

    /// `origin` returns the current window-space origin in logical points.
    pub fn origin(&self) -> Point {
        self.origin
    }

    /// `clip` returns the active window-space clip rectangle, if any.
    pub fn clip(&self) -> Option<Rect> {
        self.clip_stack.last().copied()
    }

    /// `bounds` turns a local `size` into a window-space rectangle at the current origin.
    pub fn bounds(&self, size: Size) -> Rect {
        Rect::from_origin_size(self.origin, size)
    }

    /// `with_origin` shifts the coordinate origin by `offset` while running `f`.
    pub fn with_origin(&mut self, offset: Point, f: impl FnOnce(&mut A11yBuilder<'_>)) {
        let saved = self.origin;
        self.origin = self.origin.offset(offset.x, offset.y);
        f(self);
        self.origin = saved;
    }

    /// `with_clip` intersects `local_clip` with the current clip while running `f`.
    pub fn with_clip(&mut self, local_clip: Rect, f: impl FnOnce(&mut A11yBuilder<'_>)) {
        let translated = local_clip.translate(self.origin);
        let next = match self.clip() {
            Some(prev) => prev.intersect(translated).unwrap_or(Rect::ZERO),
            None => translated,
        };
        self.clip_stack.push(next);
        f(self);
        self.clip_stack.pop();
    }

    /// `add_leaf` inserts a semantic leaf node attached to the current parent.
    pub fn add_leaf(&mut self, mut node: A11yNode) -> NodeId {
        let id = self.id_map.resolve_for_build(node.id);
        node.id = id;
        let parent = self.parent_stack.last().copied();
        node.parent = parent;
        node.children.clear();
        // A node's own clip can narrow the clip around it but never widen it.
        node.clip = match (node.clip, self.clip()) {
            (Some(own), Some(around)) => Some(own.intersect(around).unwrap_or(Rect::ZERO)),
            (own, around) => own.or(around),
        };
        if let Some(parent_id) = parent {
            if let Some(parent_node) = self.node_mut(parent_id) {
                parent_node.children.push(id);
            }
        }
        self.nodes.push(node);
        id
    }

    /// `with_node` inserts a semantic container node and builds its descendants inside `f`.
    pub fn with_node(&mut self, node: A11yNode, f: impl FnOnce(&mut A11yBuilder<'_>)) -> NodeId {
        let id = self.add_leaf(node);
        self.parent_stack.push(id);
        f(self);
        self.parent_stack.pop();
        id
    }

    /// `node_mut` looks up a previously added node by `id` for relation updates.
    pub fn node_mut(&mut self, id: NodeId) -> Option<&mut A11yNode> {
        let live = self.id_map.resolve_live(id);
        self.nodes.iter_mut().find(|node| node.id == live)
    }

    pub(crate) fn finish(self) -> Vec<A11yNode> {
        self.nodes
    }
}

pub(crate) fn dump_snapshot(snapshot: &A11ySnapshot) -> String {
    let mut out = String::new();
    let _ = write!(
        out,
        "revision={} root=#{}",
        snapshot.revision,
        snapshot.root.raw()
    );
    if let Some(focus) = snapshot.focus {
        let _ = write!(out, " focus=#{}", focus.raw());
    }
    if let Some(active) = snapshot.active_descendant {
        let _ = write!(out, " active=#{}", active.raw());
    }
    out.push('\n');
    let mut visited = BTreeSet::new();
    dump_node(snapshot, snapshot.root, 0, &mut visited, &mut out);
    out
}

fn dump_node(
    snapshot: &A11ySnapshot,
    id: NodeId,
    depth: usize,
    visited: &mut BTreeSet<NodeId>,
    out: &mut String,
) {
    if !visited.insert(id) {
        return;
    }
    let Some(node) = snapshot.node(id) else {
        return;
    };
    let indent = " ".repeat(depth * DUMP_INDENT);
    let b = node.bounds;
    let _ = write!(
        out,
        "{indent}#{} {} {:?} [{},{} {}x{}]",
        node.id.raw(),
        node.role.as_str(),
        node.name,
        b.x,
        b.y,
        b.w,
        b.h
    );
    append_list(out, "states", &node.states.names());
    append_list(out, "actions", &node.actions.standard_names());
    out.push('\n');
    for &child in &node.children {
        dump_node(snapshot, child, depth + 1, visited, out);
    }
}

fn append_list(out: &mut String, label: &str, items: &[&str]) {
    if !items.is_empty() {
        let _ = write!(out, " {label}=[{}]", items.join(", "));
    }
}
