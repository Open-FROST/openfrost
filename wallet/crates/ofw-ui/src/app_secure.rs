//! This module keeps what the user types into a secure field out of every snapshot and pending
//! event that [`crate::App`] publishes.

use std::collections::{BTreeMap, BTreeSet};

use crate::access::{A11yEvent, A11yNode, A11ySnapshot, NodeId, NodeIdMap, Role};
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
/// whether a secure field held focus. `widgets` holds the raw ids of the widgets that published
/// a secure field or a node the seal removed. Such a node sits under the widget's own id or one of
/// its focus stops. `widgets` also holds the live alias of each such widget's own id.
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

/// `allows_effect` checks the chain by raw widget id. Each publish records its secure widgets by
/// raw id, so no alias, even one retired during the update, hides a secure emitter.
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
/// relations, such as a visible label. It returns the ids of the secure fields and of the nodes
/// it removed.
pub(crate) fn seal_secure_fields(nodes: &mut Vec<A11yNode>) -> BTreeSet<NodeId> {
    let mut secure = sealed_nodes(nodes);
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

/// `secure_widgets` lists the raw ids of the widgets that published one of `secure_nodes`, under
/// their own id or one of their focus stops. It lists the live alias of each such widget's own id
/// too. `id_map` must hold the ids of the build that produced `secure_nodes`.
///
/// A secure node that no widget claims that way has an unknown emitter. The list then holds the
/// root widget's raw id. Every emitter chain starts at the root, so every clipboard write drops
/// while that node is published.
pub(crate) fn secure_widgets(
    root: &dyn Widget,
    id_map: &NodeIdMap,
    secure_nodes: &BTreeSet<NodeId>,
) -> BTreeSet<NodeId> {
    let mut claims = SecureClaims::default();
    if secure_nodes.is_empty() {
        return claims.widgets;
    }
    collect_secure_widgets(root, id_map, secure_nodes, &mut claims);
    if !secure_nodes.is_subset(&claims.claimed) {
        claims.widgets.insert(root.id());
    }
    claims.widgets
}

/// `SecureClaims` collects the secure widgets of one build and the secure nodes they claim.
#[derive(Default)]
struct SecureClaims {
    widgets: BTreeSet<NodeId>,
    claimed: BTreeSet<NodeId>,
}

fn collect_secure_widgets(
    widget: &dyn Widget,
    id_map: &NodeIdMap,
    secure_nodes: &BTreeSet<NodeId>,
    claims: &mut SecureClaims,
) {
    let own = id_map.resolve_live(widget.id());
    let stops = widget.focus_stops().into_iter();
    let secure: Vec<NodeId> = stops
        .map(|id| id_map.resolve_live(id))
        .chain([own])
        .filter(|id| secure_nodes.contains(id))
        .collect();
    if !secure.is_empty() {
        claims.claimed.extend(secure);
        // A widget rebuilt through the key that moved onto the alias holds the alias as its raw
        // id, so the alias counts as secure too.
        claims.widgets.extend([widget.id(), own]);
    }
    for child in widget.children() {
        collect_secure_widgets(child, id_map, secure_nodes, claims);
    }
}

/// `sealed_nodes` lists the nodes the secure fields hide. These are the nodes below each field,
/// the nodes it owns, and the nodes below and owned by those in turn.
fn sealed_nodes(nodes: &[A11yNode]) -> BTreeSet<NodeId> {
    let index: BTreeMap<NodeId, &A11yNode> = nodes.iter().map(|n| (n.id, n)).collect();
    let mut sealed = BTreeSet::new();
    for field in nodes.iter().filter(|n| n.role == Role::SecureTextField) {
        let mut hidden = owned_subtree(&index, field.id);
        hidden.remove(&field.id);
        sealed.extend(hidden);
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
