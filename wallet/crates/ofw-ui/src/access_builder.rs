//! This module defines [`A11yBuilder`]. It collects the semantic nodes of one tree build and
//! records which widget published each node.

use std::collections::{BTreeMap, BTreeSet};

use crate::access::{A11yNode, States};
use crate::access_id::{A11yKey, NodeId, NodeIdMap};
use crate::access_record::Records;
use crate::geometry::{Point, Rect, Size};

#[path = "access_builder_finish.rs"]
mod finish;
#[path = "access_builder_place.rs"]
mod place;

use self::finish::Added;
pub(crate) use self::finish::FinishedBuild;
use self::place::Frame;
pub(crate) use self::place::Kid;

/// `Publication` records that a widget published a node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Publication {
    /// This id is the raw id the widget gave the node.
    pub(crate) given: NodeId,
    /// This id is the id the node carries in the snapshot.
    pub(crate) live: NodeId,
    /// This id is the raw id of the widget that published the node.
    pub(crate) widget: NodeId,
    /// This index names the record of the widget that published the node.
    pub(crate) record: Option<usize>,
}

/// `A11yBuilder` collects semantic nodes in reading order during a tree build. It tracks the
/// widget it builds now and records that widget as the publisher of each node it adds. It alone
/// sets each node's id, parent and children. It borrows the widget tree for `'a`, so it builds
/// each child from the list the child's parent gave.
pub struct A11yBuilder<'a> {
    id_map: &'a mut NodeIdMap,
    nodes: Vec<A11yNode>,
    /// This list holds the publication of each node in `nodes`, at the same index.
    publications: Vec<Publication>,
    /// This list holds what `add_leaf` gave each node in `nodes`, at the same index.
    added: Vec<Added>,
    /// This map holds each id the build assigned, with the index of its node in `nodes`.
    assigned: BTreeMap<NodeId, usize>,
    /// These live ids collided with a duplicate node in this build, so no widget owns them.
    collided: BTreeSet<NodeId>,
    /// This flag tells that the build is ambiguous, which locks the window. The build gave one id
    /// to two nodes, as a container that calls a child's `build_a11y` itself does. Or a widget
    /// placed a child twice or a widget from outside its `children()`. Or a widget that publishes a
    /// modal node left a child to the toolkit, which would place it inside the modal.
    ambiguous: bool,
    parent_stack: Vec<NodeId>,
    origin: Point,
    clip_stack: Vec<Rect>,
    widget: NodeId,
    /// This stack holds a frame for each widget whose build is under way, the widget built now
    /// last.
    frames: Vec<Frame<'a>>,
    records: Records,
}

impl<'a> A11yBuilder<'a> {
    /// `new` starts a build at the root widget, whose raw id is `root`.
    pub(crate) fn new(id_map: &'a mut NodeIdMap, root: NodeId) -> A11yBuilder<'a> {
        A11yBuilder {
            id_map,
            nodes: Vec::new(),
            publications: Vec::new(),
            added: Vec::new(),
            assigned: BTreeMap::new(),
            collided: BTreeSet::new(),
            ambiguous: false,
            parent_stack: Vec::new(),
            origin: Point::ZERO,
            clip_stack: Vec::new(),
            widget: root,
            frames: Vec::new(),
            records: Records::default(),
        }
    }

    /// `id_for_key` returns the persistent [`NodeId`] mapped to `key`.
    pub fn id_for_key(&mut self, key: A11yKey) -> NodeId {
        self.id_map.id_for_key(key)
    }

    /// `record_count` returns the number of widget records created so far in this build.
    pub(crate) fn record_count(&self) -> usize {
        self.records.len()
    }

    /// `has_eligible_stop_since` reports whether any widget placed at or after `start_record`
    /// declared a focus stop published as focusable, enabled and accessible.
    pub(crate) fn has_eligible_stop_since(&self, start_record: usize) -> bool {
        (start_record..self.records.len()).any(|idx| {
            self.records
                .get(idx)
                .is_some_and(|rec| rec.stops.iter().any(|&raw| self.is_eligible_stop(raw)))
        })
    }

    fn is_eligible_stop(&self, raw: NodeId) -> bool {
        let live = self.id_map.resolve_live(raw);
        self.assigned
            .get(&live)
            .and_then(|&index| self.nodes.get(index))
            .is_some_and(|node| {
                node.states.contains(States::FOCUSABLE)
                    && !node.states.contains(States::DISABLED)
                    && !node.states.contains(States::INACCESSIBLE)
            })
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
    /// id. When the build already assigned the id this node resolves to, this node gets a fresh id
    /// and the build turns ambiguous. A relation and a focus stop name a node by its id, so they
    /// can't tell such nodes apart. The app therefore publishes no node of an ambiguous build and
    /// locks the window until a build is not ambiguous. Two nodes built on one key always lock it,
    /// so the bug shows at once. Roles and relations are read when the build ends, after every
    /// `node_mut` call.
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
        self.added.push(Added::of(&node, parent));
        self.nodes.push(node);
        let record = self.current();
        if let Some(record) = record {
            self.records.publish(record, id);
        }
        self.publications.push(Publication {
            given,
            live: id,
            widget: self.widget,
            record,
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
    /// updates. It returns `None` for another widget's node, even one whose widget answers the same
    /// id. The caller can change any field but the id, the parent and the children. Changes to
    /// those have no effect, because `finish` puts back the tree the builder made. A node added as
    /// a secure field stays one, because `finish` gives it that role back. A plain node can still
    /// turn secure, which only hides more.
    ///
    /// A node keeps every `owns` entry it had during the build. Each call records the node's
    /// `owns` before it hands the node out, and `finish` gives the node every recorded entry. A
    /// caller can add `owns` entries but never take one away, so a widget that replaces its own
    /// node's relations can't unseal what the node owns.
    pub fn node_mut(&mut self, id: NodeId) -> Option<&mut A11yNode> {
        let index = *self.assigned.get(&self.id_map.resolve_live(id))?;
        if self.publications.get(index)?.record != self.current() {
            return None;
        }
        let node = self.nodes.get_mut(index)?;
        self.added.get_mut(index)?.record_owns(node);
        Some(node)
    }

    /// `assign_id` gives the next node its id. When the build already assigned `given`, or the id
    /// it resolves to now, the node is a duplicate and the id map stays as it was. Only a node
    /// that passes this check resolves `given` for the build, which can give a key a live id. The
    /// id that resolve returns gets the same check, so no two nodes of a build ever share an id.
    fn assign_id(&mut self, given: NodeId) -> NodeId {
        let resolved = self.id_map.resolve_live(given);
        let hit = [given, resolved]
            .into_iter()
            .find(|id| self.assigned.contains_key(id));
        let id = if let Some(hit) = hit {
            self.collided.insert(hit);
            self.duplicate()
        } else {
            match self.id_map.resolve_for_build(given) {
                id if self.assigned.contains_key(&id) => {
                    self.collided.insert(id);
                    self.duplicate()
                }
                id => id,
            }
        };
        self.assigned.insert(id, self.nodes.len());
        id
    }

    /// `duplicate` marks the build ambiguous and returns a fresh id for the duplicate node, so the
    /// build stays a valid tree.
    fn duplicate(&mut self) -> NodeId {
        self.ambiguous = true;
        NodeId::next()
    }

    /// `rollback` drops nodes, publications and records emitted since the checkpoint, keeping
    /// `ambiguous` sticky if already set.
    pub(super) fn rollback(
        &mut self,
        nodes: usize,
        records: usize,
        parent_slot: Option<(usize, usize)>,
    ) {
        for publication in self.publications.drain(nodes..) {
            let _ = self.assigned.remove(&publication.live);
        }
        self.nodes.truncate(nodes);
        self.added.truncate(nodes);
        self.records.rollback(records, parent_slot);
    }
}
