//! This module drains widget queues and reservations for [`crate::App`].

use std::any::Any;

use crate::access::{A11yEvent, A11ySnapshot, NodeId, NodeIdMap};
use crate::app::{DEFAULT_TITLE, INITIAL_REVISION};
use crate::app_a11y::{build_raw_snapshot, BuildRecord};
use crate::app_a11y_gate::apply_focus_to_snapshot;
use crate::app_focus::{Explicit, FocusHistory, Intents, Queued, Turn};
use crate::app_secure::TaggedEffect;
use crate::event::AppEffect;
use crate::focus::FocusManager;
use crate::geometry::{Point, Size};
use crate::render::Fonts;
use crate::theme::Theme;
use crate::viewport::DEFAULT_SCALE;
use crate::widget::{subtree_ids, LayoutCx, Widget};
use crate::widgets::dialog::{scroll_dialogs_for_focus, Reveal};
use crate::widgets::MenuLayer;

/// `reserve_widget_ids` reserves every id the tree under `widget` answers: each widget's id, focus
/// stops and published ids. `App` runs it before layout and again right before each build,
/// because layout can show a child, so no node of the build takes one of those numbers.
pub(crate) fn reserve_widget_ids(widget: &dyn Widget, id_map: &mut NodeIdMap) {
    let mut ids = Vec::new();
    subtree_ids(widget, &mut ids);
    for id in ids {
        id_map.reserve_existing(id);
    }
}

/// `reserve_and_build` builds the first snapshot after reserving the ids that layout revealed.
fn reserve_and_build(
    root: &dyn Widget,
    id_map: &mut NodeIdMap,
    size: Size,
) -> (A11ySnapshot, BuildRecord) {
    reserve_widget_ids(root, id_map);
    build_raw_snapshot(root, id_map, &DEFAULT_TITLE.into(), size, INITIAL_REVISION)
}

/// Both drains use the same path, including widgets that publish no node.
/// Recovery and layout-only passes leave other effects in the widget.
pub(crate) fn drain_widget_queues(
    widget: &mut dyn Widget,
    effects: &mut Vec<TaggedEffect>,
    events: &mut Vec<A11yEvent>,
) -> Vec<Queued> {
    let mut drain = Drain {
        other: Some((effects, events)),
        ..Drain::default()
    };
    drain.walk(widget);
    drain.focus
}

pub(crate) fn drain_focus_requests(widget: &mut dyn Widget) -> Vec<Queued> {
    let mut drain = Drain::default();
    drain.walk(widget);
    drain.focus
}

#[derive(Default)]
struct Drain<'q> {
    chain: Vec<NodeId>,
    slots: Vec<usize>,
    other: Option<(&'q mut Vec<TaggedEffect>, &'q mut Vec<A11yEvent>)>,
    focus: Vec<Queued>,
}

impl Drain<'_> {
    fn walk(&mut self, widget: &mut dyn Widget) {
        self.chain.push(widget.id());
        if let Some((effects, events)) = &mut self.other {
            for effect in widget.take_effects() {
                effects.push(TaggedEffect {
                    stack: self.chain.clone(),
                    slots: Some(self.slots.clone()),
                    effect: stamp_menu_opener(effect, widget.id()),
                });
            }
            events.extend(widget.take_a11y_events());
        }
        if let Some(target) = widget.take_focus_request() {
            self.focus.push(Queued {
                stack: self.chain.clone(),
                slots: self.slots.clone(),
                intent: Explicit(target),
            });
        }
        for (slot, child) in widget.children_mut().into_iter().enumerate() {
            self.slots.push(slot);
            self.walk(child);
            self.slots.pop();
        }
        self.chain.pop();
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
) -> (Vec<TaggedEffect>, Vec<A11yEvent>, Vec<Queued>) {
    let mut effects = Vec::new();
    let mut a11y_events = Vec::new();
    let focus_request = drain_widget_queues(root, &mut effects, &mut a11y_events);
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

/// `scroll_focused_dialog` keeps the focus target of each dialog in view, as `reveal` decides.
pub(crate) fn scroll_focused_dialog(
    root: &mut dyn Widget,
    snapshot: &A11ySnapshot,
    id_map: &NodeIdMap,
    focused: Option<NodeId>,
    reveal: Reveal,
) -> bool {
    let Some(id) = focused.filter(|&id| snapshot.node(id).is_some()) else {
        return false;
    };
    scroll_dialogs_for_focus(root, snapshot, id_map, id, reveal)
}

pub(crate) struct Initial {
    pub(crate) focus: FocusManager,
    pub(crate) history: FocusHistory,
    pub(crate) snapshot: A11ySnapshot,
    pub(crate) build: BuildRecord,
}

pub(crate) fn initial_focus_and_snapshot(
    root: &mut dyn Widget,
    theme: &Theme,
    fonts: &Fonts,
    id_map: &mut NodeIdMap,
    size: Size,
) -> Initial {
    reserve_widget_ids(root, id_map);
    sync_menu_layer_restore_focus(root, None, &BuildRecord::default(), id_map);
    let mut layout_cx = LayoutCx::new(theme, fonts, DEFAULT_SCALE);
    let _ = root.layout(&mut layout_cx, size);
    initial_focus(root, id_map, size, &mut layout_cx)
}

fn initial_focus(
    root: &mut dyn Widget,
    id_map: &mut NodeIdMap,
    size: Size,
    layout_cx: &mut LayoutCx,
) -> Initial {
    let intents = Intents::after_layout(drain_focus_requests(root));
    let (mut snapshot, mut build) = reserve_and_build(root, id_map, size);
    let mut focus = FocusManager::new();
    let mut history = FocusHistory::default();
    let mut order = build.focus_order(&snapshot);
    let turn = Turn::new(&snapshot, id_map, &build, &order);
    let result = history.apply(root, &mut focus, &turn, intents);
    let rebuilt = scroll_focused_dialog(root, &snapshot, id_map, focus.current(), Reveal::Force);
    if rebuilt {
        let _ = root.layout(layout_cx, size);
        (snapshot, build) = reserve_and_build(root, id_map, size);
        order = build.focus_order(&snapshot);
        focus.reconcile(&order);
    }
    apply_focus_to_snapshot(&mut snapshot, focus.current());
    let turn = Turn::new(&snapshot, id_map, &build, &order);
    history.commit(root, &turn, result, rebuilt);
    Initial {
        focus,
        history,
        snapshot,
        build,
    }
}

pub(crate) fn sync_menu_layer_restore_focus(
    widget: &mut dyn Widget,
    prev_focus: Option<NodeId>,
    build: &BuildRecord,
    id_map: &NodeIdMap,
) {
    let owner = prev_focus.and_then(|pf| build.records.owner(pf).map(|index| (pf, index)));
    let focus = owner.and_then(|(pf, index)| build.records.get(index).map(|rec| (pf, rec.raw)));
    walk_menu_layers(widget, focus, id_map);
}

fn walk_menu_layers(widget: &mut dyn Widget, focus: Option<(NodeId, NodeId)>, id_map: &NodeIdMap) {
    if let Some(layer) = (widget as &mut dyn Any).downcast_mut::<MenuLayer>() {
        layer.sync_restore(focus, id_map);
    }
    for child in widget.children_mut() {
        walk_menu_layers(child, focus, id_map);
    }
}
