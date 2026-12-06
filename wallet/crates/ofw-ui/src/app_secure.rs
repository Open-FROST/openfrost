//! This module keeps what the user types into a secure field out of every snapshot and pending
//! event that [`crate::App`] publishes.

use std::collections::BTreeSet;

use crate::access::{A11yEvent, A11ySnapshot, NodeId, NodeIdMap, Role};
use crate::access_builder::Publication;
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
/// or to a node the seal removed: each publisher's raw id and its live id, the node's own raw and
/// live ids, and the raw id and live id of each widget whose focus stop is such a node. `locked`
/// tells that the publish was locked, which counts every widget as secure.
#[derive(Clone, Debug, Default)]
pub(crate) struct SecureView {
    pub(crate) focus: bool,
    pub(crate) widgets: BTreeSet<NodeId>,
    pub(crate) locked: bool,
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
/// a secure field held focus at its start or its end, or when either snapshot was locked. It also
/// drops the write when a widget on the emitter chain was secure in either snapshot. It then
/// resolves `ShowMenu` openers against `id_map`.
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
/// publishes. Those hold each secure widget's raw id and live id, and each secure or sealed node's
/// raw and live ids. No id, even one retired during the update, hides a secure emitter. A locked
/// publish lets no clipboard write pass.
fn allows_effect(item: &TaggedEffect, before: &SecureView, after: &SecureView) -> bool {
    if !matches!(item.effect, AppEffect::Clipboard(_)) {
        return true;
    }
    if before.locked || after.locked {
        return false;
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

/// `secure_widgets` lists the ids that tie a widget to one of `secure_nodes`. For each such node,
/// it lists the raw id of every widget that published the node and that id's live id. It also
/// lists the raw id the node was given and its live id, because a widget rebuilt through the
/// node's key holds one of them as its own id. Then it adds every widget under `root` whose focus
/// stop is one of `secure_nodes`, by raw id and live id. An added id can only block more, so a
/// widget that names another widget's node as its stop hides no publisher. `id_map` must hold the
/// ids of the build that produced `publications`.
///
/// It walks the widget tree once, and that walk also checks each widget's id. It gives `None`
/// when two widgets in the tree have ids that resolve to one live id. Focus, actions, a modal and
/// `App::deliver_to` then can't tell those widgets apart, so the build locks the window. Focus
/// stops are not widget ids, and the walk doesn't compare them.
pub(crate) fn secure_widgets(
    root: &dyn Widget,
    publications: &[Publication],
    id_map: &NodeIdMap,
    secure_nodes: &BTreeSet<NodeId>,
) -> Option<BTreeSet<NodeId>> {
    let mut scan = WidgetScan {
        id_map,
        secure_nodes,
        seen: BTreeSet::new(),
        ids: publications
            .iter()
            .filter(|p| secure_nodes.contains(&p.live))
            .flat_map(|p| [p.widget, id_map.resolve_live(p.widget), p.given, p.live])
            .collect(),
    };
    scan.visit(root).then_some(scan.ids)
}

/// `WidgetScan` walks the widget tree once after a build. It records the live id of each widget it
/// visits, and the ids of each widget that declares a secure focus stop.
struct WidgetScan<'a> {
    id_map: &'a NodeIdMap,
    secure_nodes: &'a BTreeSet<NodeId>,
    seen: BTreeSet<NodeId>,
    ids: BTreeSet<NodeId>,
}

impl WidgetScan<'_> {
    /// `visit` records `widget` and each widget below it. It returns false as soon as a widget's
    /// id resolves to the live id of a widget it already visited.
    fn visit(&mut self, widget: &dyn Widget) -> bool {
        let live = self.id_map.resolve_live(widget.id());
        if !self.seen.insert(live) {
            return false;
        }
        if self.declares_secure_stop(widget) {
            self.ids.extend([widget.id(), live]);
        }
        widget.children().into_iter().all(|child| self.visit(child))
    }

    /// `declares_secure_stop` reports whether a focus stop of `widget` is a secure node. Keys for a
    /// stop go to the widget that declares it, so that widget holds what the user types there,
    /// even when a child published the stop's node.
    fn declares_secure_stop(&self, widget: &dyn Widget) -> bool {
        let secure = |stop: NodeId| self.secure_nodes.contains(&self.id_map.resolve_live(stop));
        !self.secure_nodes.is_empty() && widget.focus_stops().into_iter().any(secure)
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
