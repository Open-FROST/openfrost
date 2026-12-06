//! This module defines [`A11yBuilder`]. It collects the semantic nodes of one tree build and
//! records which widget published each node.

use std::collections::{BTreeMap, BTreeSet};

use crate::access::{A11yNode, Role};
use crate::access_contest::Contests;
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

/// `FinishedBuild` is what a build hands the snapshot.
pub(crate) struct FinishedBuild {
    /// These are the nodes in reading order, with their final ids, links and roles.
    pub(crate) nodes: Vec<A11yNode>,
    /// This list holds the publication of each node in `nodes`, at the same index.
    pub(crate) publications: Vec<Publication>,
    /// These are the final ids of the nodes in each contest that touches a secure field.
    pub(crate) contested: BTreeSet<NodeId>,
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
    /// This record holds each id that more than one node resolved to, with those nodes.
    contests: Contests,
    /// This list holds the index of each node `add_leaf` added as a secure field.
    fields: Vec<usize>,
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
            contests: Contests::default(),
            fields: Vec::new(),
            parent_stack: Vec::new(),
            origin: Point::ZERO,
            clip_stack: Vec::new(),
            widget: root,
        }
    }

    /// `build_child` builds `child`'s nodes and records `child` as their publisher.
    ///
    /// A container builds each child through this call. A container that calls
    /// [`Widget::build_a11y`] on a child directly publishes the child's nodes itself. A secure
    /// child then makes the container secure. Clipboard writes from the container and from all its
    /// children then drop, and its children without a node take no keys. The container and that
    /// child share one publisher, so each can reach the other's nodes through `node_mut`. Neither
    /// can turn a secure field plain.
    ///
    /// The builder returns to the current widget, origin, parent and clip when the child's build
    /// returns or unwinds. A container that catches a child's panic around this call therefore
    /// still publishes its own later nodes, in their own place. A container may catch a child's
    /// panic only around this call. `with_origin`, `with_clip` and `with_node` put back their state
    /// only when `f` returns, so a panic caught inside one of them leaves that state behind.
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
    /// id. When the build already assigned the id this node resolves to, the first node keeps the
    /// id and this node gets a fresh one. A relation names a node by its id, so it can't tell the
    /// nodes of such a contest apart. A contest is secure when one of its nodes is a secure field,
    /// or when the seal reaches one of its ids from a secure field or from another secure contest.
    /// Every node of a secure contest leaves the published tree, with the nodes below it and the
    /// nodes it owns. Roles and relations are read when the build ends, after every `node_mut`
    /// call.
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
        if node.role == Role::SecureTextField {
            self.fields.push(self.nodes.len());
        }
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
    /// back the tree the builder made. A node added as a secure field stays one, because `finish`
    /// gives it that role back. A plain node can still turn secure, which only hides more.
    pub fn node_mut(&mut self, id: NodeId) -> Option<&mut A11yNode> {
        let index = *self.assigned.get(&self.id_map.resolve_live(id))?;
        if self.publications.get(index)?.widget != self.widget {
            return None;
        }
        self.nodes.get_mut(index)
    }

    /// `finish` returns the nodes in reading order, the record of who published each one, and the
    /// ids of every node in a secure contest. Each node gets back the id and parent `add_leaf`
    /// assigned, and its relations name live ids. A node added as a secure field gets that role
    /// back. Each node's children are the nodes attached to it, in the order they were added. A
    /// widget therefore can't change the tree's shape, and every publication names its node's
    /// final id.
    pub(crate) fn finish(mut self) -> FinishedBuild {
        for &index in &self.fields {
            if let Some(node) = self.nodes.get_mut(index) {
                node.role = Role::SecureTextField;
            }
        }
        let mut children = self.children_by_parent();
        let id_map = &*self.id_map;
        let placed = self.publications.iter().zip(&self.parents);
        for (node, (publication, parent)) in self.nodes.iter_mut().zip(placed) {
            (node.id, node.parent) = (publication.live, *parent);
            node.children = children.remove(&publication.live).unwrap_or_default();
            node.relations.remap(|id| id_map.resolve_live(id));
        }
        let contested = self.contests.secure_ids(&self.nodes);
        FinishedBuild {
            nodes: self.nodes,
            publications: self.publications,
            contested,
        }
    }

    /// `assign_id` gives the next node its id. When the build already assigned `given`, or the id
    /// it resolves to now, the node gets a fresh id and the id map stays as it was. Only a node
    /// that passes this check resolves `given` for the build, which can move an alias.
    fn assign_id(&mut self, given: NodeId) -> NodeId {
        let index = self.nodes.len();
        let held = [given, self.id_map.resolve_live(given)];
        let held = held.into_iter().find(|id| self.assigned.contains_key(id));
        let id = match held {
            Some(held) => {
                self.contests.record(held, self.assigned[&held], index);
                NodeId::next()
            }
            None => self.id_map.resolve_for_build(given),
        };
        self.assigned.insert(id, index);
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
