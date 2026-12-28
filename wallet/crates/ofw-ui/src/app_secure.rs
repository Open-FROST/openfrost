//! This module keeps what the user types into a secure field out of every snapshot and pending
//! event that [`crate::App`] publishes.

use std::collections::BTreeSet;

use crate::access::{A11yEvent, A11ySnapshot, NodeId, NodeIdMap, Role};
use crate::access_builder::Publication;
use crate::access_record::Records;
use crate::event::{AppEffect, Event, Key};
use crate::widget::Widget;

/// `TaggedEffect` carries an effect with its emitter chain: the raw ids of the widgets from the
/// root to the widget that queued it. `slots` gives, for an effect a widget queued on itself, the
/// slot of each widget after the root among its parent's children. An effect a widget made during
/// a dispatch has none, because the dispatch reached that widget through the build's records.
pub(crate) struct TaggedEffect {
    pub(crate) stack: Vec<NodeId>,
    pub(crate) slots: Option<Vec<usize>>,
    pub(crate) effect: AppEffect,
}

/// `SecureView` records what one published snapshot says about secure input. `focus` tells
/// whether keys needed secure handling: a secure field held focus, or the snapshot was locked.
/// `widgets` holds the ids that tie a widget to a secure field or to a node the seal removed: each
/// publisher's raw id and its live id, the node's own raw and live ids, and the raw id and live id
/// of each widget whose focus stop or anchor is such a node. A widget's anchor is the node it was
/// placed under, so a widget placed under a sealed node is secure too.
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
        | Event::ImeUnmark
        | Event::ImePreedit { .. }
        | Event::ImePreeditRange { .. }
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

/// `filter_clipboard_effects` drops every clipboard write produced during an event or update when
/// a secure field held focus at its start or its end, or when either snapshot was locked. It also
/// drops the write when a widget on the emitter chain was secure in either snapshot. A write or a
/// context menu a widget queued on itself drops when the published build never completed that
/// widget. An event-time menu drops when its opener never completed. It then resolves `ShowMenu`
/// openers against `id_map`.
pub(crate) fn filter_clipboard_effects(
    tagged: Vec<TaggedEffect>,
    id_map: &NodeIdMap,
    before: &SecureView,
    after: (&SecureView, &Records),
) -> Vec<AppEffect> {
    tagged
        .into_iter()
        .filter(|item| allows_effect(item, before, after.0) && placed(item, after.1, id_map))
        .map(|item| resolve_effect_opener(item.effect, id_map))
        .collect()
}

/// `allows_effect` checks each raw widget id on the chain against the secure ids of both
/// publishes. Those hold each secure widget's raw id and live id, and each secure or sealed node's
/// raw and live ids. No id, even one retired during the update, hides a secure emitter. A locked
/// publish counts as secure focus, so it lets no clipboard write pass.
fn allows_effect(item: &TaggedEffect, before: &SecureView, after: &SecureView) -> bool {
    if !matches!(item.effect, AppEffect::Clipboard(_)) {
        return true;
    }
    let secure = |id: &NodeId| before.widgets.contains(id) || after.widgets.contains(id);
    !before.focus && !after.focus && !item.stack.iter().any(secure)
}

/// `placed` reports whether the published build completed the widget that queued a clipboard write
/// or opened a context menu. A container that catches a child's build panic leaves the widgets
/// below the panic unbuilt or unfinished, so no secure check saw those widgets. Their writes drop,
/// and their menus drop too because no record holds their openers.
fn placed(item: &TaggedEffect, records: &Records, id_map: &NodeIdMap) -> bool {
    let guarded = matches!(
        item.effect,
        AppEffect::Clipboard(_) | AppEffect::ShowMenu { .. }
    );
    if let Some(slots) = item.slots.as_ref().filter(|_| guarded) {
        return records.placed(&item.stack, slots);
    }
    if let AppEffect::ShowMenu { opener, .. } = item.effect {
        return opener.is_some_and(|raw| {
            records
                .find_live(raw, id_map)
                .is_some_and(|i| records.is_completed(i))
        });
    }
    true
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

/// `secure_widgets` lists the ids that tie a widget to `secure_nodes` or to an incomplete build.
/// For each secure node, it lists the publisher's raw and live ids, and the node's given and live
/// ids. It adds every widget in `records` that touches a secure node. It then walks the tree under
/// `root`, adding every widget with a secure focus stop or an incomplete build. `id_map` must hold
/// the ids of the build that produced `publications` and `records`.
pub(crate) fn secure_widgets(
    root: &dyn Widget,
    records: &Records,
    publications: &[Publication],
    id_map: &NodeIdMap,
    secure_nodes: &BTreeSet<NodeId>,
) -> BTreeSet<NodeId> {
    let mut ids: BTreeSet<NodeId> = publications
        .iter()
        .filter(|p| secure_nodes.contains(&p.live))
        .flat_map(|p| [p.widget, id_map.resolve_live(p.widget), p.given, p.live])
        .collect();
    for (index, record) in records.iter().enumerate() {
        if records.touches(index, secure_nodes) {
            ids.extend([record.raw, id_map.resolve_live(record.raw)]);
        }
    }
    scan_tree_secure(root, records, id_map, secure_nodes, &mut ids);
    ids
}

fn scan_tree_secure(
    root: &dyn Widget,
    records: &Records,
    id_map: &NodeIdMap,
    secure_nodes: &BTreeSet<NodeId>,
    ids: &mut BTreeSet<NodeId>,
) {
    let root_rec = (records.raw(0) == Some(root.id())).then_some(0);
    let mut stack = vec![(root, root_rec)];
    while let Some((widget, rec_opt)) = stack.pop() {
        let incomplete = rec_opt.is_none_or(|idx| !records.is_completed(idx));
        let secure_stop = !secure_nodes.is_empty()
            && widget
                .focus_stops()
                .into_iter()
                .any(|stop| secure_nodes.contains(&id_map.resolve_live(stop)));
        if incomplete || secure_stop {
            let raw = widget.id();
            ids.extend([raw, id_map.resolve_live(raw)]);
        }
        push_children(widget, rec_opt, records, &mut stack);
    }
}

/// `tree_is_sound` reports whether the tree under `root` has distinct widget ids and no unplaced
/// widget with a stop on a published node. It walks the whole tree through `children()`, built or
/// not, so a widget below a caught panic still counts. Two widgets on one live id lock the window,
/// because a menu opener and a pointer capture name their widget by id. An unplaced widget
/// published no node, so any stop it declares on a published node names another widget's node and
/// locks the window. Focus stops are not widget ids, and the id check skips focus stops.
pub(crate) fn tree_is_sound(root: &dyn Widget, records: &Records, id_map: &NodeIdMap) -> bool {
    let mut seen = BTreeSet::new();
    let root_rec = (records.raw(0) == Some(root.id())).then_some(0);
    let mut stack = vec![(root, root_rec)];
    while let Some((widget, rec_opt)) = stack.pop() {
        if !seen.insert(id_map.resolve_live(widget.id())) {
            return false;
        }
        if rec_opt.is_none() && has_published_stop(widget, records, id_map) {
            return false;
        }
        push_children(widget, rec_opt, records, &mut stack);
    }
    true
}

fn has_published_stop(widget: &dyn Widget, records: &Records, id_map: &NodeIdMap) -> bool {
    widget
        .focus_stops()
        .into_iter()
        .any(|stop| records.publisher(id_map.resolve_live(stop)).is_some())
}

fn push_children<'a>(
    widget: &'a dyn Widget,
    rec_opt: Option<usize>,
    records: &Records,
    stack: &mut Vec<(&'a dyn Widget, Option<usize>)>,
) {
    for (slot, child) in widget.children().into_iter().enumerate() {
        let kid = rec_opt
            .and_then(|r| records.at_slot(r, slot))
            .filter(|&k| records.raw(k) == Some(child.id()));
        stack.push((child, kid));
    }
}

/// `scrub_text_events` keeps a pending text or composition event only while its node is published
/// as a plain text node. A field that turned secure, or left the tree and may return as a secure
/// field under another id, loses the text its events carried. A locked snapshot keeps no text
/// event. Caret and selection events carry only offsets and stay.
pub(crate) fn scrub_text_events(events: &mut Vec<A11yEvent>, next: &A11ySnapshot) {
    let plain = |id: NodeId| {
        !next.locked
            && next
                .node(id)
                .is_some_and(|n| n.role != Role::SecureTextField)
    };
    events.retain(|ev| match ev {
        A11yEvent::TextChanged { id, .. }
        | A11yEvent::CompositionUpdated { id, .. }
        | A11yEvent::CompositionCommitted { id, .. } => plain(*id),
        _ => true,
    });
}
