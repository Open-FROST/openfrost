//! This module finishes an [`A11yBuilder`] build. It puts back what `add_leaf` gave each node and
//! hands the nodes to the snapshot.

use std::collections::{BTreeMap, BTreeSet};

use super::{A11yBuilder, Publication};
use crate::access::{A11yNode, Role};
use crate::access_id::NodeId;
use crate::access_reach::{seal_plan, seal_takes_a_keeper};
use crate::access_record::Records;

/// `FinishedBuild` is what a build hands the snapshot.
pub(crate) struct FinishedBuild {
    /// These are the nodes in reading order, with their final ids, links and roles.
    pub(crate) nodes: Vec<A11yNode>,
    /// This list holds the publication of each node in `nodes`, at the same index.
    pub(crate) publications: Vec<Publication>,
    /// These are the ids of the nodes the seal hides, as [`seal_plan`] finds them.
    pub(crate) sealed: BTreeSet<NodeId>,
    /// This flag tells that the build is ambiguous, which locks the window. The build gave one id
    /// to two nodes, or its seal would take the root it publishes or a modal node. Or a widget
    /// placed a child twice or a widget from outside its `children()`. Or a widget that publishes a
    /// modal node left a child to the toolkit, which would place it inside the modal.
    pub(crate) ambiguous: bool,
    /// These records hold what the build knows of each widget it placed.
    pub(crate) records: Records,
}

/// `Added` records what `add_leaf` gave a node, and every `owns` entry the node had during the
/// build, so `finish` can put them back.
pub(super) struct Added {
    parent: Option<NodeId>,
    secure: bool,
    owns: Vec<NodeId>,
}

impl Added {
    /// `of` records `node` as `add_leaf` adds it under `parent`.
    pub(super) fn of(node: &A11yNode, parent: Option<NodeId>) -> Added {
        Added {
            parent,
            secure: node.role == Role::SecureTextField,
            owns: node.relations.owns.clone(),
        }
    }

    /// `record_owns` adds each `owns` entry of `node` that this record lacks, in order.
    pub(super) fn record_owns(&mut self, node: &A11yNode) {
        for &id in &node.relations.owns {
            if !self.owns.contains(&id) {
                self.owns.push(id);
            }
        }
    }

    /// `restore` gives `node` back the secure role and every `owns` entry it had during the build.
    /// The recorded entries come first, and the entries only the final node holds follow them.
    fn restore(&mut self, node: &mut A11yNode) {
        if self.secure {
            node.role = Role::SecureTextField;
        }
        self.record_owns(node);
        node.relations.owns = std::mem::take(&mut self.owns);
    }
}

impl A11yBuilder<'_> {
    /// `finish` returns the nodes in reading order, the record of who published each one, the ids
    /// of every node the seal hides, and the record of each widget. Each node gets back the id and
    /// parent `add_leaf` assigned, and its relations name live ids. A node added as a secure field
    /// gets that role back, and each node gets back every `owns` entry it had during the build.
    /// Each node's children are the nodes attached to it, in the order they were added. A widget
    /// therefore can't change the tree's shape, and every publication names its node's final id.
    pub(crate) fn finish(mut self) -> FinishedBuild {
        let mut children = self.children_by_parent();
        let id_map = &*self.id_map;
        let placed = self.publications.iter().zip(&mut self.added);
        for (node, (publication, added)) in self.nodes.iter_mut().zip(placed) {
            added.restore(node);
            (node.id, node.parent) = (publication.live, added.parent);
            node.children = children.remove(&publication.live).unwrap_or_default();
            node.relations.remap(|id| id_map.resolve_live(id));
        }
        let sealed = seal_plan(&self.nodes);
        let ambiguous = self.ambiguous || seal_takes_a_keeper(&self.nodes, &sealed);
        self.records.clear_collided(&self.collided);
        self.records.seal_stops(id_map);
        FinishedBuild {
            nodes: self.nodes,
            publications: self.publications,
            sealed,
            ambiguous,
            records: self.records,
        }
    }

    fn children_by_parent(&self) -> BTreeMap<NodeId, Vec<NodeId>> {
        let mut children: BTreeMap<NodeId, Vec<NodeId>> = BTreeMap::new();
        for (publication, added) in self.publications.iter().zip(&self.added) {
            if let Some(parent) = added.parent {
                children.entry(parent).or_default().push(publication.live);
            }
        }
        children
    }
}
