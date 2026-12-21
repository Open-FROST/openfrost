//! This module builds and normalizes accessibility snapshots and enforces modal isolation for
//! [`crate::App`].

use std::collections::{BTreeMap, BTreeSet};

use crate::access::{A11yBuilder, A11yNode, A11ySnapshot, NodeId, NodeIdMap, Role, States};
use crate::access_builder::{FinishedBuild, Publication};
use crate::access_reach::published_root;
use crate::access_record::Records;
use crate::access_relations::{ancestors, is_descendant_or_owned, owned_subtree};
use crate::app_reach::{reach_of, Reach, Secure};
use crate::app_seal::seal_secure_fields;
use crate::app_secure::{secure_widgets, tree_is_sound};
use crate::focus::{collect_focus_order, collect_stops_within};
use crate::geometry::{Point, Rect, Size};
use crate::widget::Widget;
use crate::widgets::dialog::offer_fallback_headings;

/// `BuildRecord` is what [`crate::App`] keeps from the build of its snapshot, beside the snapshot.
#[derive(Clone, Debug, Default)]
pub(crate) struct BuildRecord {
    /// These are the ids that tie a widget to a secure field or to a node the seal removed. They
    /// come from the build's records: who published each node, the focus stops each widget
    /// declares, and each widget's anchor, the node it was placed under. A widget placed under a
    /// sealed node is secure too. The record of a locked snapshot holds none, because the lock
    /// counts every widget as secure.
    pub(crate) secure_widgets: BTreeSet<NodeId>,
    /// This list records which widget published each node of the snapshot. `action_target` reads
    /// it. The record of a locked snapshot holds none.
    pub(crate) publications: Vec<Publication>,
    /// These records hold each widget's own nodes, its anchor and its focus stops. Every site that
    /// maps a node to a widget, or a widget to a node, reads them. The records of a locked
    /// snapshot stay, so a composition that ends can still reach its owner.
    pub(crate) records: Records,
    /// This reach tells which widgets input may reach. The reach of a locked snapshot is empty.
    pub(crate) reach: Reach,
}

impl BuildRecord {
    /// `action_target` gives the id by which the widget tree knows the node `live`. That is the
    /// publisher's own id when it resolves to `live`, and else the id the publisher gave the node.
    pub(crate) fn action_target(&self, live: NodeId, id_map: &NodeIdMap) -> NodeId {
        match self.publications.iter().find(|p| p.live == live) {
            Some(p) if id_map.resolve_live(p.widget) == live => p.widget,
            Some(p) => p.given,
            None => live,
        }
    }

    /// `focus_order` lists the focus stops of `snapshot`, which this build produced.
    pub(crate) fn focus_order(&self, snapshot: &A11ySnapshot) -> Vec<NodeId> {
        collect_focus_order(&self.records, &self.reach, snapshot)
    }

    /// `all_stops` lists the stops of `snapshot` as `focus_order` does, without the open modal's
    /// scope. Modal isolation still leaves out the stops of widgets that modal covers.
    pub(crate) fn all_stops(&self, snapshot: &A11ySnapshot) -> Vec<NodeId> {
        collect_stops_within(&self.records, &self.reach, snapshot, &None)
    }
}

/// `build_raw_snapshot` builds the next snapshot without focus, and the record of its build. An
/// ambiguous build gives a locked snapshot. So does a tree whose widgets share a live id or hold
/// an unplaced stray focus stop.
pub(crate) fn build_raw_snapshot(
    root: &dyn Widget,
    id_map: &mut NodeIdMap,
    title: &crate::A11yText,
    size: Size,
    revision: u64,
) -> (A11ySnapshot, BuildRecord) {
    let mut builder = A11yBuilder::new(id_map, root.id());
    builder.build_root(root);
    let done = builder.finish();
    if !tree_is_sound(root, &done.records, id_map) {
        return locked_snapshot(id_map, title, size, revision, done.records);
    }
    match settle(root, done, id_map, title, size) {
        Ok((root_id, nodes, record)) => {
            let mut snapshot = unfocused(revision, root_id, nodes);
            let stops = |snap: &A11ySnapshot| record.all_stops(snap);
            offer_fallback_headings(root, &mut snapshot, id_map, &stops);
            (snapshot, record)
        }
        Err(records) => locked_snapshot(id_map, title, size, revision, records),
    }
}

/// `settle` turns a finished build into the root, the nodes and the record of its snapshot. It
/// gives back only the build's records when the build must lock the window.
fn settle(
    root: &dyn Widget,
    mut done: FinishedBuild,
    id_map: &mut NodeIdMap,
    title: &crate::A11yText,
    size: Size,
) -> Result<(NodeId, Vec<A11yNode>, BuildRecord), Records> {
    if done.ambiguous || !done.records.stops_stay_below() {
        return Err(done.records);
    }
    let root_id = ensure_window_root(&mut done.nodes, id_map, title, size);
    let secure_nodes = normalize_snapshot_nodes(&mut done.nodes, &done.sealed);
    let (recs, pubs) = (&done.records, &done.publications);
    let sw = secure_widgets(root, recs, pubs, id_map, &secure_nodes);
    let secure = Secure {
        ids: &sw,
        nodes: &secure_nodes,
    };
    let record = BuildRecord {
        reach: reach_of(&done.records, &done.nodes, secure),
        secure_widgets: sw,
        publications: done.publications,
        records: done.records,
    };
    Ok((root_id, done.nodes, record))
}

/// `locked_snapshot` builds the snapshot of an ambiguous build. It holds only the synthetic
/// window root, named `title`, with no children and no actions, and it says it is locked. Its
/// record holds no secure widget and no publication, because the lock already counts every widget
/// as secure. It keeps the build's `records`.
fn locked_snapshot(
    id_map: &mut NodeIdMap,
    title: &crate::A11yText,
    size: Size,
    revision: u64,
    records: Records,
) -> (A11ySnapshot, BuildRecord) {
    let id = id_map.window_root_id(&BTreeSet::new());
    let snapshot = A11ySnapshot {
        locked: true,
        ..unfocused(revision, id, vec![window(id, title, size)])
    };
    let record = BuildRecord {
        records,
        ..BuildRecord::default()
    };
    (snapshot, record)
}

/// `window` builds a window root under `id` that covers `size`.
fn window(id: NodeId, title: &crate::A11yText, size: Size) -> A11yNode {
    A11yNode::new(
        id,
        Role::Window,
        title,
        Rect::from_origin_size(Point::ZERO, size),
    )
}

/// `unfocused` builds a snapshot of `nodes` under `root` without focus or events.
fn unfocused(revision: u64, root: NodeId, nodes: Vec<A11yNode>) -> A11ySnapshot {
    A11ySnapshot {
        revision,
        root,
        nodes,
        focus: None,
        active_descendant: None,
        events: Vec::new(),
        locked: false,
    }
}

fn normalize_snapshot_nodes(
    nodes: &mut Vec<A11yNode>,
    sealed: &BTreeSet<NodeId>,
) -> BTreeSet<NodeId> {
    prune_relations(nodes);
    let secure_nodes = seal_secure_fields(nodes, sealed);
    for node in &mut *nodes {
        crate::access_text::filter_range_text(node);
    }
    expose_focus_actions(nodes);
    apply_modal_isolation(nodes);
    strip_blocked_actions(nodes);
    secure_nodes
}

fn ensure_window_root(
    nodes: &mut Vec<A11yNode>,
    id_map: &mut NodeIdMap,
    title: &crate::A11yText,
    size: Size,
) -> NodeId {
    if let Some(id) = published_root(nodes) {
        return id;
    }
    let top: Vec<NodeId> = nodes
        .iter()
        .filter(|n| n.parent.is_none())
        .map(|n| n.id)
        .collect();
    let used: BTreeSet<NodeId> = nodes.iter().map(|node| node.id).collect();
    let win_id = id_map.window_root_id(&used);
    let mut window = window(win_id, title, size);
    window.children = top;
    for node in nodes.iter_mut().filter(|node| node.parent.is_none()) {
        node.parent = Some(win_id);
    }
    nodes.insert(0, window);
    win_id
}

/// `prune_relations` drops relation targets a bridge couldn't resolve. These are targets missing
/// from the tree, a node's own ancestors in `owns`, and an active descendant outside its
/// container. The published tree then passes its own validator, and each node's active
/// descendant agrees with the snapshot's.
fn prune_relations(nodes: &mut [A11yNode]) {
    let present: BTreeSet<NodeId> = nodes.iter().map(|n| n.id).collect();
    for node in nodes.iter_mut() {
        node.relations.retain(|id| present.contains(&id));
    }
    let index: BTreeMap<NodeId, &A11yNode> = nodes.iter().map(|n| (n.id, n)).collect();
    let fixes: Vec<(BTreeSet<NodeId>, bool)> = nodes
        .iter()
        .map(|n| {
            let mut above = ancestors(n.id, &index);
            above.insert(n.id);
            let stray = n
                .relations
                .active_descendant
                .is_some_and(|a| !is_descendant_or_owned(n.id, a, &index));
            (above, stray)
        })
        .collect();
    for (node, (above, stray)) in nodes.iter_mut().zip(fixes) {
        node.relations.owns.retain(|id| !above.contains(id));
        if stray {
            node.relations.active_descendant = None;
        }
    }
}

fn apply_modal_isolation(nodes: &mut [A11yNode]) {
    let Some(modal_id) = nodes
        .iter()
        .rev()
        .find(|node| node.states.contains(States::MODAL))
        .map(|node| node.id)
    else {
        return;
    };
    let (inside, above) = {
        let index: BTreeMap<NodeId, &A11yNode> = nodes.iter().map(|n| (n.id, n)).collect();
        (owned_subtree(&index, modal_id), ancestors(modal_id, &index))
    };
    for node in nodes.iter_mut() {
        if above.contains(&node.id) {
            node.actions.clear();
        } else if !inside.contains(&node.id) {
            node.states.insert(States::INACCESSIBLE);
        }
    }
    clear_hidden_active_descendants(nodes);
}

fn clear_hidden_active_descendants(nodes: &mut [A11yNode]) {
    let hidden: BTreeSet<NodeId> = nodes
        .iter()
        .filter(|n| n.states.contains(States::INACCESSIBLE))
        .map(|n| n.id)
        .collect();
    for node in nodes.iter_mut().filter(|n| !hidden.contains(&n.id)) {
        if node
            .relations
            .active_descendant
            .is_some_and(|a| hidden.contains(&a))
        {
            node.relations.active_descendant = None;
        }
    }
}

/// `expose_focus_actions` gives every focusable node the `focus` action, so an assistive tool can
/// focus each node the keyboard can reach. `strip_blocked_actions` then clears it again on
/// disabled and inaccessible nodes.
fn expose_focus_actions(nodes: &mut [A11yNode]) {
    for node in nodes.iter_mut() {
        if node.states.contains(States::FOCUSABLE) {
            node.actions.focus = true;
        }
    }
}

fn strip_blocked_actions(nodes: &mut [A11yNode]) {
    for node in nodes.iter_mut() {
        if node.states.contains(States::DISABLED) || node.states.contains(States::INACCESSIBLE) {
            node.actions.clear();
        }
    }
}
