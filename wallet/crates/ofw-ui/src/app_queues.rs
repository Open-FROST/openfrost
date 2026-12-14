//! This module drains widget queues and reservations for [`crate::App`].

use std::any::Any;

use crate::access::{A11yAction, A11yEvent, A11yResult, A11ySnapshot, NodeId, NodeIdMap};
use crate::app::{DEFAULT_TITLE, INITIAL_REVISION};
use crate::app_a11y::{build_raw_snapshot, BuildRecord};
use crate::app_a11y_gate::{apply_focus_to_snapshot, resolve_a11y_focus_target};
use crate::app_secure::TaggedEffect;
use crate::event::AppEffect;
use crate::focus::FocusManager;
use crate::geometry::{Point, Size};
use crate::render::Fonts;
use crate::theme::Theme;
use crate::viewport::DEFAULT_SCALE;
use crate::widget::{LayoutCx, Widget};
use crate::widgets::dialog::{resolve_dialog_initial_focus, scroll_dialogs_for_focus};
use crate::widgets::MenuLayer;

/// `reserve_widget_ids` reserves every id the tree under `widget` answers: each widget's id, focus
/// stops and published ids. `App` runs it before layout and again right before each build,
/// because layout can show a child, so no node of the build takes one of those numbers.
pub(crate) fn reserve_widget_ids(widget: &dyn Widget, id_map: &mut NodeIdMap) {
    id_map.reserve_existing(widget.id());
    for id in widget
        .focus_stops()
        .into_iter()
        .chain(widget.published_ids())
    {
        id_map.reserve_existing(id);
    }
    for child in widget.children() {
        reserve_widget_ids(child, id_map);
    }
}

/// `reserve_and_build` builds the first snapshot after reserving the ids that layout revealed.
fn reserve_and_build(
    root: &dyn Widget,
    id_map: &mut NodeIdMap,
    size: Size,
) -> (A11ySnapshot, BuildRecord) {
    reserve_widget_ids(root, id_map);
    build_raw_snapshot(root, id_map, DEFAULT_TITLE, size, INITIAL_REVISION)
}

/// `drain_widget_queues` takes the effects, accessibility events and focus request each widget
/// under `widget` queued on itself. It tags each effect with the widget's chain and slots, so the
/// clipboard guard can tell whether the published build placed that widget.
pub(crate) fn drain_widget_queues(
    widget: &mut dyn Widget,
    effects: &mut Vec<TaggedEffect>,
    events: &mut Vec<A11yEvent>,
    focus_request: &mut Option<Option<NodeId>>,
) {
    let mut drain = Drain {
        chain: Vec::new(),
        slots: Vec::new(),
        effects,
        events,
        focus_request,
    };
    drain.walk(widget);
}

/// `Drain` is one walk that takes the widgets' queues. `chain` and `slots` name the widget it is
/// at: the raw ids from the root down, and each one's slot among its parent's children.
struct Drain<'q> {
    chain: Vec<NodeId>,
    slots: Vec<usize>,
    effects: &'q mut Vec<TaggedEffect>,
    events: &'q mut Vec<A11yEvent>,
    focus_request: &'q mut Option<Option<NodeId>>,
}

impl Drain<'_> {
    fn walk(&mut self, widget: &mut dyn Widget) {
        self.chain.push(widget.id());
        for effect in widget.take_effects() {
            self.effects.push(TaggedEffect {
                stack: self.chain.clone(),
                slots: Some(self.slots.clone()),
                effect: stamp_menu_opener(effect, widget.id()),
            });
        }
        self.events.extend(widget.take_a11y_events());
        if let Some(req) = widget.take_focus_request() {
            *self.focus_request = Some(req);
        }
        for (slot, child) in widget.children_mut().into_iter().enumerate() {
            self.slots.push(slot);
            self.walk(child);
            let _ = self.slots.pop();
        }
        let _ = self.chain.pop();
    }
}

/// `stamp_menu_opener` names the widget `raw`, which queued the menu, as its opener, whatever
/// opener the widget supplied. A menu's opener names a widget, and only the queuing widget is sure
/// to be the right one. The clipboard filter later resolves the opener to the widget's live id,
/// which `App::deliver_to_opener` matches against the ids of the widgets in the published build.
fn stamp_menu_opener(mut effect: AppEffect, raw: NodeId) -> AppEffect {
    if let AppEffect::ShowMenu { opener, .. } = &mut effect {
        *opener = Some(raw);
    }
    effect
}

pub(crate) fn translate_menu_effects(effects: &mut [TaggedEffect], origin: Point) {
    for item in effects {
        if let AppEffect::ShowMenu { at, .. } = &mut item.effect {
            *at = at.offset(origin.x, origin.y);
        }
    }
}

pub(crate) fn push_redraw(effects: &mut Vec<AppEffect>) {
    if !effects.contains(&AppEffect::Redraw) {
        effects.push(AppEffect::Redraw);
    }
}

pub(crate) fn drain_root(
    root: &mut dyn Widget,
) -> (Vec<TaggedEffect>, Vec<A11yEvent>, Option<Option<NodeId>>) {
    let mut effects = Vec::new();
    let mut a11y_events = Vec::new();
    let mut focus_request = None;
    drain_widget_queues(root, &mut effects, &mut a11y_events, &mut focus_request);
    (effects, a11y_events, focus_request)
}

pub(crate) fn clean_explicit_events(
    mut explicit: Vec<A11yEvent>,
    id_map: &NodeIdMap,
) -> Vec<A11yEvent> {
    explicit.retain(|ev| !ev.core_derived());
    for ev in &mut explicit {
        ev.remap_ids(|id| id_map.resolve_live(id));
    }
    explicit
}

pub(crate) fn resolve_focus_action(
    id: NodeId,
    action: &A11yAction,
    result: A11yResult,
    next: &A11ySnapshot,
    order: &[NodeId],
    id_map: &NodeIdMap,
    focus_request: &mut Option<Option<NodeId>>,
) -> A11yResult {
    if *action != A11yAction::Focus || result == A11yResult::Rejected {
        return result;
    }
    let resolved = focus_request.map(|t| t.map(|x| id_map.resolve_live(x)));
    match resolve_a11y_focus_target(id, result, resolved, next, order) {
        Some(target) => {
            *focus_request = Some(target);
            A11yResult::Handled
        }
        None => A11yResult::Rejected,
    }
}

pub(crate) fn drain_focus_requests(widget: &mut dyn Widget) -> Option<Option<NodeId>> {
    let mut focus = widget.take_focus_request();
    for child in widget.children_mut() {
        if let Some(req) = drain_focus_requests(child) {
            focus = Some(req);
        }
    }
    focus
}

pub(crate) fn apply_focus_pair(
    focus: &mut FocusManager,
    id_map: &NodeIdMap,
    order: &[NodeId],
    primary: Option<Option<NodeId>>,
    fallback: Option<Option<NodeId>>,
) -> bool {
    let mut moved = false;
    let mut accepted = false;
    if let Some(req) = primary {
        let resolved = req.map(|id| id_map.resolve_live(id));
        if resolved.is_none_or(|id| order.contains(&id)) {
            moved |= focus.set(resolved, order);
            accepted = true;
        }
    }
    if !accepted {
        if let Some(req) = fallback {
            let resolved = req.map(|id| id_map.resolve_live(id));
            moved |= focus.set(resolved, order);
        }
    }
    focus.reconcile(order) || moved
}

/// `scroll_focused_dialog` keeps the focus target of each dialog in view. `force` scrolls even
/// when the target stayed where the last publish found it, as after a focus move.
pub(crate) fn scroll_focused_dialog(
    root: &mut dyn Widget,
    snapshot: &A11ySnapshot,
    id_map: &NodeIdMap,
    focused: Option<NodeId>,
    force: bool,
) -> bool {
    let Some(id) = focused.filter(|&id| snapshot.node(id).is_some()) else {
        return false;
    };
    scroll_dialogs_for_focus(root, snapshot, id_map, id, force)
}

pub(crate) fn initial_focus_and_snapshot(
    root: &mut dyn Widget,
    theme: &Theme,
    fonts: &Fonts,
    id_map: &mut NodeIdMap,
    size: Size,
) -> (FocusManager, A11ySnapshot, BuildRecord) {
    reserve_widget_ids(root, id_map);
    let mut layout_cx = LayoutCx::new(theme, fonts, DEFAULT_SCALE);
    let _ = root.layout(&mut layout_cx, size);
    let initial_req = drain_focus_requests(root);
    let (mut snapshot, mut build) = reserve_and_build(root, id_map, size);
    let mut focus = FocusManager::new();
    let order = build.focus_order(&snapshot);
    let (dlg_req, _) = resolve_dialog_initial_focus(root, &snapshot, id_map, &order);
    let _ = apply_focus_pair(&mut focus, id_map, &order, initial_req, dlg_req);
    if scroll_focused_dialog(root, &snapshot, id_map, focus.current(), true) {
        let _ = root.layout(&mut layout_cx, size);
        (snapshot, build) = reserve_and_build(root, id_map, size);
    }
    apply_focus_to_snapshot(&mut snapshot, focus.current());
    (focus, snapshot, build)
}

pub(crate) fn sync_menu_layer_restore_focus(
    widget: &mut dyn Widget,
    prev_focus: Option<NodeId>,
    build: &BuildRecord,
    id_map: &NodeIdMap,
) {
    let Some(pf) = prev_focus else {
        return;
    };
    let Some(owner) = build.records.owner(pf) else {
        return;
    };
    let Some(rec) = build.records.get(owner) else {
        return;
    };
    let owner_live = id_map.resolve_live(rec.raw);
    walk_menu_layers(widget, pf, rec.raw, owner_live, id_map);
}

fn walk_menu_layers(
    widget: &mut dyn Widget,
    pf: NodeId,
    owner_raw: NodeId,
    owner_live: NodeId,
    id_map: &NodeIdMap,
) {
    if let Some(layer) = (widget as &mut dyn Any).downcast_mut::<MenuLayer>() {
        layer.capture_opener_stop(pf, owner_raw, owner_live, id_map);
    }
    for child in widget.children_mut() {
        walk_menu_layers(child, pf, owner_raw, owner_live, id_map);
    }
}
