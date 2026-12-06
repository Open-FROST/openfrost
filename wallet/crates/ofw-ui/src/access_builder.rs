//! This module defines [`A11yBuilder`]. It collects the semantic nodes of one tree build and
//! records which widget published each node.

use std::collections::BTreeMap;

use crate::access::A11yNode;
use crate::access_id::{A11yKey, NodeId, NodeIdMap};
use crate::geometry::{Point, Rect, Size};
use crate::widget::Widget;

/// `Publication` records that a widget published a node.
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
/// sets each node's id, parent and children.
pub struct A11yBuilder<'a> {
    id_map: &'a mut NodeIdMap,
    nodes: Vec<A11yNode>,
    /// This list holds the publication of each node in `nodes`, at the same index.
    publications: Vec<Publication>,
    /// This list holds the parent `add_leaf` attached each node in `nodes` to, at the same index.
    parents: Vec<Option<NodeId>>,
    /// This map holds each id the build assigned, with the index of its node in `nodes`.
    assigned: BTreeMap<NodeId, usize>,
    parent_stack: Vec<NodeId>,
    origin: Point,
    clip_stack: Vec<Rect>,
    widget: NodeId,
}

impl<'a> A11yBuilder<'a> {
    /// `new` starts a build at the root widget, whose raw id is `root`.
    pub(crate) fn new(id_map: &'a mut NodeIdMap, root: NodeId) -> A11yBuilder<'a> {
        A11yBuilder {
            id_map,
            nodes: Vec::new(),
            publications: Vec::new(),
            parents: Vec::new(),
            assigned: BTreeMap::new(),
            parent_stack: Vec::new(),
            origin: Point::ZERO,
            clip_stack: Vec::new(),
            widget: root,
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
    /// The builder returns to the current widget, origin, parent and clip when the child's build
    /// returns or unwinds. A container that catches a child's panic therefore still publishes its
    /// own later nodes, in their own place.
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

    /// `add_leaf` inserts a semantic leaf node attached to the current parent. The builder sets the
    /// node's id, parent and children, whatever the node carried. Each node in a build gets its own
    /// id. When the build already assigned the id this node resolves to, the first node keeps it
    /// and this node gets a fresh id, so no two views of the tree can name different nodes.
    pub fn add_leaf(&mut self, mut node: A11yNode) -> NodeId {
        let given = node.id;
        let id = self.assign_id(given);
        let parent = self.parent_stack.last().copied();
        (node.id, node.parent) = (id, parent);
        node.children.clear();
        // A node's own clip can narrow the clip around it but never widen it.
        node.clip = match (node.clip, self.clip()) {
            (Some(own), Some(around)) => Some(own.intersect(around).unwrap_or(Rect::ZERO)),
            (own, around) => own.or(around),
        };
        self.nodes.push(node);
        self.parents.push(parent);
        self.publications.push(Publication {
            given,
            live: id,
            widget: self.widget,
        });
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

    /// `node_mut` looks up a node that the widget built now published, for relation and state
    /// updates. It returns `None` for another widget's node. The caller can change any field but
    /// the id, the parent and the children. Changes to those have no effect, because `finish` puts
    /// back the tree the builder made.
    pub fn node_mut(&mut self, id: NodeId) -> Option<&mut A11yNode> {
        let index = *self.assigned.get(&self.id_map.resolve_live(id))?;
        if self.publications.get(index)?.widget != self.widget {
            return None;
        }
        self.nodes.get_mut(index)
    }

    /// `finish` returns the nodes in reading order and the record of who published each one. Each
    /// node gets back the id and parent `add_leaf` assigned. Each node's children are the nodes
    /// attached to it, in the order they were added. A widget therefore can't change the tree's
    /// shape, and every publication names its node's final id.
    pub(crate) fn finish(mut self) -> (Vec<A11yNode>, Vec<Publication>) {
        let mut children = self.children_by_parent();
        let placed = self.publications.iter().zip(&self.parents);
        for (node, (publication, parent)) in self.nodes.iter_mut().zip(placed) {
            (node.id, node.parent) = (publication.live, *parent);
            node.children = children.remove(&publication.live).unwrap_or_default();
        }
        (self.nodes, self.publications)
    }

    /// `assign_id` resolves `given` for this build and records the result. An id the build already
    /// assigned gives way to a fresh one.
    fn assign_id(&mut self, given: NodeId) -> NodeId {
        let mut id = self.id_map.resolve_for_build(given);
        if self.assigned.contains_key(&id) {
            id = NodeId::next();
        }
        self.assigned.insert(id, self.nodes.len());
        id
    }

    fn children_by_parent(&self) -> BTreeMap<NodeId, Vec<NodeId>> {
        let mut children: BTreeMap<NodeId, Vec<NodeId>> = BTreeMap::new();
        for (publication, parent) in self.publications.iter().zip(&self.parents) {
            if let Some(parent) = parent {
                children.entry(*parent).or_default().push(publication.live);
            }
        }
        children
    }
}

/// `ChildScope` makes a child the widget a builder builds now. Dropping it, on return or on
/// unwind, puts back the builder state from before the child: the current widget, the origin, and
/// the parent and clip stacks. A child whose build unwinds inside `with_node`, `with_origin` or
/// `with_clip` therefore leaves nothing behind for the nodes built after it.
struct ChildScope<'b, 'a> {
    builder: &'b mut A11yBuilder<'a>,
    parent: NodeId,
    origin: Point,
    parents: usize,
    clips: usize,
}

impl<'b, 'a> ChildScope<'b, 'a> {
    fn enter(builder: &'b mut A11yBuilder<'a>, child: NodeId) -> ChildScope<'b, 'a> {
        let parent = std::mem::replace(&mut builder.widget, child);
        let (origin, parents) = (builder.origin, builder.parent_stack.len());
        let clips = builder.clip_stack.len();
        ChildScope {
            builder,
            parent,
            origin,
            parents,
            clips,
        }
    }
}

impl Drop for ChildScope<'_, '_> {
    fn drop(&mut self) {
        let builder = &mut *self.builder;
        builder.widget = self.parent;
        builder.origin = self.origin;
        builder.parent_stack.truncate(self.parents);
        builder.clip_stack.truncate(self.clips);
    }
}
