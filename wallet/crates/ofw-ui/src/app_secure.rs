//! This module keeps what the user types into a secure field out of every snapshot and pending
//! event that [`crate::App`] publishes.

use std::collections::{BTreeMap, BTreeSet};

use crate::access::{A11yEvent, A11yNode, A11ySnapshot, NodeId, NodeIdMap, Role};
use crate::access_builder::Publication;
use crate::access_relations::owned_subtree;
use crate::event::{AppEffect, Event, Key};
use crate::widget::Widget;

/// `TaggedEffect` carries an effect with its emitter chain: the raw ids of the widgets from the
/// root to the widget that queued it.
pub(crate) struct TaggedEffect {
    pub(crate) stack: Vec<NodeId>,
    pub(crate) effect: AppEffect,
}

/// `SecureView` records what one published snapshot says about secure input. `focus` tells
/// whether a secure field held focus. `widgets` holds the ids that tie a widget to a secure field
/// or to a node the seal removed: each publisher's raw id and its live alias, the node's own raw
/// and live ids, and the raw id and live alias of each widget whose focus stop is such a node.
#[derive(Clone, Debug, Default)]
pub(crate) struct SecureView {
    pub(crate) focus: bool,
    pub(crate) widgets: BTreeSet<NodeId>,
}

pub(crate) fn is_secure_node(snapshot: &A11ySnapshot, id: NodeId) -> bool {
    snapshot
        .node(id)
        .is_some_and(|node| node.role == Role::SecureTextField)
}

/// `stops_at_secure_field` lists the events a focused secure field keeps from its ancestors. A key
/// that types a character stops there with its release, unless Cmd or Ctrl makes it a shortcut.
pub(crate) fn stops_at_secure_field(ev: &Event) -> bool {
    match *ev {
        Event::Key { key, mods, .. } if types_text(key) => !mods.cmd && !mods.ctrl,
        Event::Text(_)
        | Event::Paste(_)
        | Event::ImeCommit(_)
        | Event::ImePreedit { .. }
        | Event::ImeReplace { .. } => true,
        _ => false,
    }
}

/// `types_text` reports whether a press of `key` can carry typed text. The space bar is a named key
/// but types a space, so it counts as a character key. Every other named key types nothing.
fn types_text(key: Key) -> bool {
    matches!(key, Key::Char(_) | Key::Space)
}

pub(crate) fn secure_focus_stops(
    focus: Option<NodeId>,
    snapshot: &A11ySnapshot,
    ev: &Event,
) -> bool {
    focus.is_some_and(|id| is_secure_node(snapshot, id) && stops_at_secure_field(ev))
}

pub(crate) fn is_secure_focus(snapshot: &A11ySnapshot) -> bool {
    snapshot
        .focus
        .is_some_and(|id| is_secure_node(snapshot, id))
}

/// `filter_clipboard_effects` drops every clipboard write produced during an event or update when
/// a secure field held focus at its start or its end. It also drops the write when a widget on the
/// emitter chain was secure in either snapshot. It then resolves `ShowMenu` openers against
/// `id_map`.
pub(crate) fn filter_clipboard_effects(
    tagged: Vec<TaggedEffect>,
    id_map: &NodeIdMap,
    before: &SecureView,
    after: &SecureView,
) -> Vec<AppEffect> {
    tagged
        .into_iter()
        .filter(|item| allows_effect(item, before, after))
        .map(|item| resolve_effect_opener(item.effect, id_map))
        .collect()
}

/// `allows_effect` checks each raw widget id on the chain against the secure ids of both
/// publishes. Those hold each secure widget's raw id and live alias, and each secure or sealed
/// node's raw and live ids. No alias, even one retired during the update, hides a secure emitter.
fn allows_effect(item: &TaggedEffect, before: &SecureView, after: &SecureView) -> bool {
    if !matches!(item.effect, AppEffect::Clipboard(_)) {
        return true;
    }
    let secure = |id: &NodeId| before.widgets.contains(id) || after.widgets.contains(id);
    !before.focus && !after.focus && !item.stack.iter().any(secure)
}

fn resolve_effect_opener(mut effect: AppEffect, id_map: &NodeIdMap) -> AppEffect {
    if let AppEffect::ShowMenu {
        opener: Some(id), ..
    } = &mut effect
    {
        *id = id_map.resolve_live(*id);
    }
    effect
}

/// `seal_secure_fields` publishes every secure text field as a leaf without value or text. A
/// widget could put the typed text into another node's name or text, so the nodes below the field
/// and the nodes it owns leave the tree with every link to them. The field keeps its other
/// relations, such as a visible label. The nodes in `contested` leave the tree too, with the nodes
/// below them and the nodes they own. It returns the ids of the secure fields and of the nodes it
/// removed.
pub(crate) fn seal_secure_fields(
    nodes: &mut Vec<A11yNode>,
    contested: &BTreeSet<NodeId>,
) -> BTreeSet<NodeId> {
    let mut secure = sealed_nodes(nodes, contested);
    nodes.retain(|n| !secure.contains(&n.id));
    for node in nodes.iter_mut() {
        node.children.retain(|id| !secure.contains(id));
        node.relations.retain(|id| !secure.contains(&id));
        if node.role == Role::SecureTextField {
            node.value = None;
            node.text = None;
            node.relations.owns.clear();
            node.relations.active_descendant = None;
        }
    }
    let fields = nodes.iter().filter(|n| n.role == Role::SecureTextField);
    secure.extend(fields.map(|n| n.id));
    secure
}

/// `secure_widgets` lists the ids that tie a widget to one of `secure_nodes`. For each such node,
/// it lists the raw id of every widget that published the node and that id's live alias. It also
/// lists the raw id the node was given and its live id, because a widget rebuilt through the
/// node's key holds one of them as its own id. Then it adds every widget under `root` whose focus
/// stop is one of `secure_nodes`, by raw id and live alias. An added id can only block more, so a
/// widget that names another widget's node as its stop hides no publisher. `id_map` must hold the
/// ids of the build that produced `publications`.
pub(crate) fn secure_widgets(
    root: &dyn Widget,
    publications: &[Publication],
    id_map: &NodeIdMap,
    secure_nodes: &BTreeSet<NodeId>,
) -> BTreeSet<NodeId> {
    if secure_nodes.is_empty() {
        return BTreeSet::new();
    }
    let mut ids: BTreeSet<NodeId> = publications
        .iter()
        .filter(|p| secure_nodes.contains(&p.live))
        .flat_map(|p| [p.widget, id_map.resolve_live(p.widget), p.given, p.live])
        .collect();
    add_stop_owners(root, id_map, secure_nodes, &mut ids);
    ids
}

/// `add_stop_owners` adds `widget` and each widget below it whose focus stop is one of
/// `secure_nodes`. Keys for a stop go to the widget that declares it, so that widget holds what
/// the user types there, even when a child published the stop's node.
fn add_stop_owners(
    widget: &dyn Widget,
    id_map: &NodeIdMap,
    secure_nodes: &BTreeSet<NodeId>,
    ids: &mut BTreeSet<NodeId>,
) {
    let mut stops = widget.focus_stops().into_iter();
    if stops.any(|stop| secure_nodes.contains(&id_map.resolve_live(stop))) {
        ids.extend([widget.id(), id_map.resolve_live(widget.id())]);
    }
    for child in widget.children() {
        add_stop_owners(child, id_map, secure_nodes, ids);
    }
}

/// `sealed_nodes` lists the nodes the seal hides. These are the nodes below each secure field and
/// the nodes it owns, and the nodes below and owned by those in turn. They are also the nodes in
/// `contested`, with the nodes below them and the nodes they own.
fn sealed_nodes(nodes: &[A11yNode], contested: &BTreeSet<NodeId>) -> BTreeSet<NodeId> {
    let index: BTreeMap<NodeId, &A11yNode> = nodes.iter().map(|n| (n.id, n)).collect();
    let mut sealed = BTreeSet::new();
    for field in nodes.iter().filter(|n| n.role == Role::SecureTextField) {
        let mut hidden = owned_subtree(&index, field.id);
        hidden.remove(&field.id);
        sealed.extend(hidden);
    }
    for &id in contested {
        sealed.extend(owned_subtree(&index, id));
    }
    sealed
}

/// `scrub_text_events` keeps a pending text or composition event only while its node is published
/// as a plain text node. A field that turned secure, or left the tree and may return as a secure
/// field under an alias, loses the text its events carried. Caret and selection events carry
/// only offsets and stay.
pub(crate) fn scrub_text_events(events: &mut Vec<A11yEvent>, next: &A11ySnapshot) {
    let plain = |id: NodeId| {
        next.node(id)
            .is_some_and(|n| n.role != Role::SecureTextField)
    };
    events.retain(|ev| match ev {
        A11yEvent::TextChanged { id, .. }
        | A11yEvent::CompositionUpdated { id, .. }
        | A11yEvent::CompositionCommitted { id, .. } => plain(*id),
        _ => true,
    });
}
