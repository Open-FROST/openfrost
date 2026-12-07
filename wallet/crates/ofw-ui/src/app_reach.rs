//! This module decides, once for each publish, which widgets keys and pointer events may reach.
//! It reads each widget's own nodes from the build's records, never the node a widget id names.

use std::collections::{BTreeMap, BTreeSet};

use crate::access::{A11yNode, NodeId, States};
use crate::access_record::Records;
use crate::focus::modal_scope_of;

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

/// `Scan` holds what deciding the reach of one publish reads: its nodes by id, the nodes inside
/// its open modal, and the raw ids of its secure widgets.
struct Scan<'a> {
    nodes: BTreeMap<NodeId, &'a A11yNode>,
    modal: Option<BTreeSet<NodeId>>,
    secure: &'a BTreeSet<NodeId>,
}

/// `Place` is what the reach of a widget's parent hands the widget.
#[derive(Clone, Copy, Default)]
struct Place {
    inside: bool,
    secure: bool,
}

/// `reach_of` decides the reach of each widget in `records`, published as `nodes`, with the
/// secure ids `secure`. While a modal is open, keys reach only the widgets inside it, and pointer
/// events also pass through the widgets above those. A widget takes keys only while its top node
/// is enabled and accessible. A widget whose top node isn't published takes keys only when
/// neither it nor a widget above it is secure.
pub(crate) fn reach_of(records: &Records, nodes: &[A11yNode], secure: &BTreeSet<NodeId>) -> Reach {
    let scan = Scan {
        nodes: nodes.iter().map(|node| (node.id, node)).collect(),
        modal: modal_scope_of(nodes),
        secure,
    };
    let order = records.preorder();
    let mut places = vec![Place::default(); records.len()];
    let mut reach = Reach {
        keys: vec![false; records.len()],
        pointer: vec![scan.modal.is_none(); records.len()],
    };
    for &index in &order {
        let above = records.get(index).and_then(|r| r.parent).map(|p| places[p]);
        places[index] = scan.place(records, index, above.unwrap_or_default());
        reach.keys[index] = scan.takes_keys(records, index, places[index]);
    }
    for &index in order.iter().rev() {
        reach.pointer[index] |= places[index].inside;
        let parent = records.get(index).and_then(|r| r.parent);
        if let Some(parent) = parent.filter(|_| reach.pointer[index]) {
            reach.pointer[parent] = true;
        }
    }
    reach
}

impl Scan<'_> {
    /// `top` gives the published top node of the widget `index` names.
    fn top(&self, records: &Records, index: usize) -> Option<&A11yNode> {
        records
            .top(index)
            .and_then(|id| self.nodes.get(&id).copied())
    }

    /// `place` decides where the widget `index` names sits. It is inside the modal when its top
    /// node is, or when its parent is, unless its own top node is hidden. It is secure when it or
    /// a widget above it is.
    fn place(&self, records: &Records, index: usize, above: Place) -> Place {
        let top = self.top(records, index);
        let in_modal = |node: &A11yNode| self.modal.as_ref().is_some_and(|m| m.contains(&node.id));
        let inside = match top {
            Some(node) => (above.inside || in_modal(node)) && !is_hidden(node),
            None => above.inside,
        };
        let raw = records.raw(index);
        let secure = above.secure || raw.is_some_and(|raw| self.secure.contains(&raw));
        Place { inside, secure }
    }

    fn takes_keys(&self, records: &Records, index: usize, place: Place) -> bool {
        let reached = self.modal.is_none() || place.inside;
        let ready = match self.top(records, index) {
            Some(node) => !node.states.contains(States::DISABLED) && !is_hidden(node),
            None => !place.secure,
        };
        reached && ready
    }
}

fn is_hidden(node: &A11yNode) -> bool {
    node.states.contains(States::INACCESSIBLE)
}
