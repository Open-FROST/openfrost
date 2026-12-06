//! This module defines [`A11yBuilder`]. It collects the semantic nodes of one tree build and
//! records which widget published each node.

use crate::access::A11yNode;
use crate::access_id::{A11yKey, NodeId, NodeIdMap};
use crate::geometry::{Point, Rect, Size};
use crate::widget::Widget;

/// `Publication` records that a widget published a node or changed it through
/// [`A11yBuilder::node_mut`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Publication {
    /// This id is the raw id the widget gave the node.
    pub(crate) given: NodeId,
    /// This id is the id the node carries in the snapshot.
    pub(crate) live: NodeId,
    /// This id is the raw id of the widget that published the node.
    pub(crate) widget: NodeId,
}

/// `A11yBuilder` collects semantic nodes in reading order during a tree build. It tracks the
/// widget it builds now and records that widget as the publisher of each node it adds. It alone
/// assigns node ids.
pub struct A11yBuilder<'a> {
    id_map: &'a mut NodeIdMap,
    nodes: Vec<A11yNode>,
    /// This list holds the id `add_leaf` assigned to each node in `nodes`, at the same index.
    ids: Vec<NodeId>,
    parent_stack: Vec<NodeId>,
    origin: Point,
    clip_stack: Vec<Rect>,
    widget: NodeId,
    publications: Vec<Publication>,
}

impl<'a> A11yBuilder<'a> {
    /// `new` starts a build at the root widget, whose raw id is `root`.
    pub(crate) fn new(id_map: &'a mut NodeIdMap, root: NodeId) -> A11yBuilder<'a> {
        A11yBuilder {
            id_map,
            nodes: Vec::new(),
            ids: Vec::new(),
            parent_stack: Vec::new(),
            origin: Point::ZERO,
            clip_stack: Vec::new(),
            widget: root,
            publications: Vec::new(),
        }
    }

    /// `build_child` builds `child`'s nodes and records `child` as their publisher.
    ///
    /// A container builds each child through this call. A container that calls
    /// [`Widget::build_a11y`] on a child directly publishes the child's nodes itself. That is
    /// safe, but a secure child then makes the container secure. Clipboard writes from the
    /// container and from all its children then drop, and its children without a node take no
    /// keys.
    ///
    /// The builder returns to the current widget when the child's build returns or unwinds, so a
    /// container that catches a child's panic still publishes its own later nodes.
    pub fn build_child(&mut self, child: &dyn Widget) -> Option<NodeId> {
        let scope = ChildScope::enter(self, child.id());
        child.build_a11y(scope.builder)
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
        let given = node.id;
        let id = self.id_map.resolve_for_build(given);
        node.id = id;
        let parent = self.parent_stack.last().copied();
        node.parent = parent;
        node.children.clear();
        // A node's own clip can narrow the clip around it but never widen it.
        node.clip = match (node.clip, self.clip()) {
            (Some(own), Some(around)) => Some(own.intersect(around).unwrap_or(Rect::ZERO)),
            (own, around) => own.or(around),
        };
        if let Some(parent_node) = parent.and_then(|p| self.find_node_mut(p)) {
            parent_node.children.push(id);
        }
        self.nodes.push(node);
        self.ids.push(id);
        self.record(given, id);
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

    /// `node_mut` looks up a previously added node by `id` for relation updates. The caller can
    /// change any field except the id, its role included, so the widget built now counts as a
    /// second publisher of the node. A changed id has no effect, because `finish` puts back the id
    /// `add_leaf` assigned.
    pub fn node_mut(&mut self, id: NodeId) -> Option<&mut A11yNode> {
        let live = self.id_map.resolve_live(id);
        let index = self.index_of(live)?;
        self.record(id, live);
        self.nodes.get_mut(index)
    }

    fn find_node_mut(&mut self, id: NodeId) -> Option<&mut A11yNode> {
        let index = self.index_of(self.id_map.resolve_live(id))?;
        self.nodes.get_mut(index)
    }

    fn index_of(&self, live: NodeId) -> Option<usize> {
        self.ids.iter().position(|&id| id == live)
    }

    fn record(&mut self, given: NodeId, live: NodeId) {
        self.publications.push(Publication {
            given,
            live,
            widget: self.widget,
        });
    }

    /// `finish` returns the nodes in reading order and the record of who published each one. Each
    /// node gets back the id `add_leaf` assigned, so every publication names its node's final id.
    pub(crate) fn finish(mut self) -> (Vec<A11yNode>, Vec<Publication>) {
        for (node, id) in self.nodes.iter_mut().zip(self.ids) {
            node.id = id;
        }
        (self.nodes, self.publications)
    }
}

/// `ChildScope` makes a child the widget a builder builds now. Dropping it, on return or on
/// unwind, makes the previous widget current again.
struct ChildScope<'b, 'a> {
    builder: &'b mut A11yBuilder<'a>,
    parent: NodeId,
}

impl<'b, 'a> ChildScope<'b, 'a> {
    fn enter(builder: &'b mut A11yBuilder<'a>, child: NodeId) -> ChildScope<'b, 'a> {
        let parent = std::mem::replace(&mut builder.widget, child);
        ChildScope { builder, parent }
    }
}

impl Drop for ChildScope<'_, '_> {
    fn drop(&mut self) {
        self.builder.widget = self.parent;
    }
}
