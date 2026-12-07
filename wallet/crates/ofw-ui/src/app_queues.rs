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
    effects: &mut Vec<TaggedEffect>,
    events: &mut Vec<A11yEvent>,
    focus_request: &mut Option<Option<NodeId>>,
) {
    let mut stack = Vec::new();
    drain_walk(widget, &mut stack, effects, events, focus_request);
}

fn drain_walk(
    widget: &mut dyn Widget,
    stack: &mut Vec<NodeId>,
    effects: &mut Vec<TaggedEffect>,
    events: &mut Vec<A11yEvent>,
    focus_request: &mut Option<Option<NodeId>>,
) {
    stack.push(widget.id());
    for effect in widget.take_effects() {
        effects.push(TaggedEffect {
            stack: stack.clone(),
            effect: stamp_menu_opener(effect, widget.id()),
        });
    }
    events.extend(widget.take_a11y_events());
    if let Some(req) = widget.take_focus_request() {
        *focus_request = Some(req);
    }
    for child in widget.children_mut() {
        drain_walk(child, stack, effects, events, focus_request);
    }
    let _ = stack.pop();
}

/// `stamp_menu_opener` names the widget `raw` as a menu's opener. The clipboard filter later
/// resolves the opener to the widget's live id, which `App::deliver_to_opener` matches against
/// the ids of the widgets in the published build.
fn stamp_menu_opener(mut effect: AppEffect, raw: NodeId) -> AppEffect {
    if let AppEffect::ShowMenu { opener, .. } = &mut effect {
        let _ = opener.get_or_insert(raw);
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
