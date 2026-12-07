//! This module decides, once for each publish, which widgets keys and pointer events may reach.
//! It reads each widget's own nodes and anchor from the build's records, never the node a widget
//! id names.

use std::collections::{BTreeMap, BTreeSet};

use crate::access::{A11yNode, NodeId, States};
use crate::access_record::Records;
use crate::focus::modal_scope_of;

#[cfg(test)]
#[path = "app_reach_tests.rs"]
mod tests;

/// `Reach` records, for each widget of one publish, whether keys and pointer events may reach it.
/// It indexes widgets as the build's records do. A widget it doesn't know takes nothing, so the
/// reach of a locked publish, which is empty, lets no input through.
#[derive(Clone, Debug, Default)]
pub(crate) struct Reach {
    keys: Vec<bool>,
    pointer: Vec<bool>,
}

impl Reach {
    /// `takes_keys` reports whether keyboard input may reach the widget `index` names.
    pub(crate) fn takes_keys(&self, index: usize) -> bool {
        self.keys.get(index).copied().unwrap_or(false)
    }

    /// `routes_pointer` reports whether pointer input may reach the widget `index` names, or pass
    /// through it to a widget below.
    pub(crate) fn routes_pointer(&self, index: usize) -> bool {
        self.pointer.get(index).copied().unwrap_or(false)
    }
}

/// `Secure` names what one publish holds secure: the ids that tie a widget to a secure field or a
/// sealed node, and the ids of those nodes.
pub(crate) struct Secure<'a> {
    pub(crate) ids: &'a BTreeSet<NodeId>,
    pub(crate) nodes: &'a BTreeSet<NodeId>,
}

/// `Region` tells where a widget sits against the open modal.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Region {
    Inside,
    Outside,
    /// The widget published nodes both inside and outside the modal.
    Across,
}

/// `Scan` holds what deciding the reach of one publish reads: its nodes by id, the nodes inside
/// its open modal, and what it holds secure.
struct Scan<'a> {
    nodes: BTreeMap<NodeId, &'a A11yNode>,
    modal: Option<BTreeSet<NodeId>>,
    secure: Secure<'a>,
}

/// `reach_of` decides the reach of each widget in `records`, published as `nodes`. While a modal
/// is open, keys reach only the widgets inside it. Pointer events also reach a widget with nodes
/// both inside and outside, and pass through the widgets above all of those. A widget takes keys
/// only while its first published node is enabled and accessible. A widget without a published
/// node takes keys only when neither it nor a widget above it is secure.
pub(crate) fn reach_of(records: &Records, nodes: &[A11yNode], secure: Secure) -> Reach {
    let scan = Scan {
        nodes: nodes.iter().map(|node| (node.id, node)).collect(),
        modal: modal_scope_of(nodes),
        secure,
    };
    let order = records.preorder();
    let mut shielded = vec![false; records.len()];
    let mut reach = Reach {
        keys: vec![false; records.len()],
        pointer: vec![scan.modal.is_none(); records.len()],
    };
    for &index in &order {
        let parent = records.get(index).and_then(|record| record.parent);
        shielded[index] = parent.is_some_and(|p| shielded[p]) || scan.is_secure(records, index);
        let region = scan.region(records, index);
        reach.keys[index] = scan.takes_keys(records, index, region, shielded[index]);
        reach.pointer[index] |= region != Region::Outside;
    }
    for &index in order.iter().rev() {
        let parent = records.get(index).and_then(|record| record.parent);
        if let Some(parent) = parent.filter(|_| reach.pointer[index]) {
            reach.pointer[parent] = true;
        }
    }
    reach
}

impl Scan<'_> {
    /// `present` lists the nodes of the widget `index` names that the snapshot publishes.
    fn present(&self, records: &Records, index: usize) -> Vec<&A11yNode> {
        let own = records.get(index).map_or(&[][..], |record| &record.own);
        own.iter()
            .filter_map(|id| self.nodes.get(id).copied())
            .collect()
    }

    /// `region` gives the region of the widget `index` names: that of its published nodes, or
    /// that of its anchor when it publishes none. A sealed anchor, or none, is outside.
    fn region(&self, records: &Records, index: usize) -> Region {
        let present = self.present(records, index);
        if present.is_empty() {
            let anchor = records.get(index).and_then(|record| record.anchor);
            let node = anchor.and_then(|id| self.nodes.get(&id).copied());
            return match node.is_some_and(|node| self.in_modal(node)) {
                true => Region::Inside,
                false => Region::Outside,
            };
        }
        match present.iter().filter(|node| self.in_modal(node)).count() {
            0 => Region::Outside,
            inside if inside == present.len() => Region::Inside,
            _ => Region::Across,
        }
    }

    /// `in_modal` reports whether the open modal's scope holds `node`. A node a widget hides inside
    /// the modal still counts as inside. `takes_keys` checks the widget's first node on its own.
    fn in_modal(&self, node: &A11yNode) -> bool {
        let scope = self.modal.as_ref();
        scope.is_some_and(|scope| scope.contains(&node.id))
    }

    /// `is_secure` reports whether the widget `index` names is secure: it published a secure field
    /// or a sealed node, declares a stop on one, has a sealed anchor, or answers a secure id.
    fn is_secure(&self, records: &Records, index: usize) -> bool {
        let raw = records.raw(index);
        records.touches(index, self.secure.nodes)
            || raw.is_some_and(|raw| self.secure.ids.contains(&raw))
    }

    fn takes_keys(&self, records: &Records, index: usize, region: Region, shielded: bool) -> bool {
        let reached = self.modal.is_none() || region == Region::Inside;
        let first = records.first_published(index, |id| self.nodes.get(&id).copied());
        let ready = match first {
            Some(node) => !node.states.contains(States::DISABLED) && !is_hidden(node),
            None => !shielded,
        };
        reached && ready
    }
}

fn is_hidden(node: &A11yNode) -> bool {
    node.states.contains(States::INACCESSIBLE)
}
