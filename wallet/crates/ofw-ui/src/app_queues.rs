//! This module drains widget queues and reservations for [`crate::App`].

use crate::access::{A11yEvent, NodeId, NodeIdMap};
use crate::app_secure::TaggedEffect;
use crate::event::AppEffect;
use crate::geometry::Point;
use crate::widget::Widget;

pub(crate) fn reserve_widget_ids(widget: &dyn Widget, id_map: &mut NodeIdMap) {
    id_map.reserve_existing(widget.id());
    for stop in widget.focus_stops() {
        id_map.reserve_existing(stop);
    }
    for child in widget.children() {
        reserve_widget_ids(child, id_map);
    }
}

pub(crate) fn drain_widget_queues(
    widget: &mut dyn Widget,
    id_map: &NodeIdMap,
    effects: &mut Vec<TaggedEffect>,
    events: &mut Vec<A11yEvent>,
    focus_request: &mut Option<Option<NodeId>>,
) {
    let mut stack = Vec::new();
    drain_walk(widget, id_map, &mut stack, effects, events, focus_request);
}

fn drain_walk(
    widget: &mut dyn Widget,
    id_map: &NodeIdMap,
    stack: &mut Vec<NodeId>,
    effects: &mut Vec<TaggedEffect>,
    events: &mut Vec<A11yEvent>,
    focus_request: &mut Option<Option<NodeId>>,
) {
    let live = id_map.resolve_live(widget.id());
    stack.push(live);
    for effect in widget.take_effects() {
        effects.push(TaggedEffect {
            stack: stack.clone(),
            effect: stamp_menu_opener(effect, live),
        });
    }
    events.extend(widget.take_a11y_events());
    if let Some(req) = widget.take_focus_request() {
        *focus_request = Some(req);
    }
    for child in widget.children_mut() {
        drain_walk(child, id_map, stack, effects, events, focus_request);
    }
    let _ = stack.pop();
}

fn stamp_menu_opener(mut effect: AppEffect, live: NodeId) -> AppEffect {
    if let AppEffect::ShowMenu { opener, .. } = &mut effect {
        let _ = opener.get_or_insert(live);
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
