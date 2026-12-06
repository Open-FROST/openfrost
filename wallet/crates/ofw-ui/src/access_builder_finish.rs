//! This module finishes an [`A11yBuilder`] build. It puts back what `add_leaf` gave each node and
//! hands the nodes to the snapshot.

use std::collections::{BTreeMap, BTreeSet};

use super::{A11yBuilder, Publication};
use crate::access::{A11yNode, Role};
use crate::access_id::NodeId;
use crate::access_reach::seal_plan;

/// `FinishedBuild` is what a build hands the snapshot.
pub(crate) struct FinishedBuild {
    /// These are the nodes in reading order, with their final ids, links and roles.
    pub(crate) nodes: Vec<A11yNode>,
    /// This list holds the publication of each node in `nodes`, at the same index.
    pub(crate) publications: Vec<Publication>,
    /// These are the ids of the nodes the seal hides, as [`seal_plan`] finds them.
    pub(crate) sealed: BTreeSet<NodeId>,
}

/// `Added` records what `add_leaf` gave a node, so `finish` can put it back.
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

    /// `restore` gives `node` back the secure role and each `owns` entry it was added with. The
    /// entries a `node_mut` call added stay, after those.
    fn restore(&self, node: &mut A11yNode) {
        if self.secure {
            node.role = Role::SecureTextField;
        }
        let owns = std::mem::take(&mut node.relations.owns);
        let later = owns.into_iter().filter(|id| !self.owns.contains(id));
        node.relations.owns = self.owns.iter().copied().chain(later).collect();
    }
}

impl A11yBuilder<'_> {
    /// `finish` returns the nodes in reading order, the record of who published each one, and the
    /// ids of every node the seal hides. Each node gets back the id and parent `add_leaf`
    /// assigned, and its relations name live ids. A node added as a secure field gets that role
    /// back, and each node gets back the `owns` entries it was added with. Each node's children are
    /// the nodes attached to it, in the order they were added. A widget therefore can't change the
    /// tree's shape, and every publication names its node's final id. Once the secure contests are
    /// decided, no node owns a contested id.
    pub(crate) fn finish(mut self) -> FinishedBuild {
        let mut children = self.children_by_parent();
        let id_map = &*self.id_map;
        let placed = self.publications.iter().zip(&self.added);
        for (node, (publication, added)) in self.nodes.iter_mut().zip(placed) {
            added.restore(node);
            (node.id, node.parent) = (publication.live, added.parent);
            node.children = children.remove(&publication.live).unwrap_or_default();
            node.relations.remap(|id| id_map.resolve_live(id));
        }
        // The secure contests are decided first, so they still see the owns that named them.
        let sealed = seal_plan(&self.nodes, &self.contests);
        self.contests.drop_owned(&mut self.nodes);
        FinishedBuild {
            nodes: self.nodes,
            publications: self.publications,
            sealed,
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
