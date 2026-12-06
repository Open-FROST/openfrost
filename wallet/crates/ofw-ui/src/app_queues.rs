//! This module drains widget queues and reservations for [`crate::App`].

use crate::access::{A11yEvent, NodeId, NodeIdMap};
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
    effects: &mut Vec<AppEffect>,
    events: &mut Vec<A11yEvent>,
    focus_request: &mut Option<Option<NodeId>>,
) {
    effects.extend(widget.take_effects());
    events.extend(widget.take_a11y_events());
    if let Some(req) = widget.take_focus_request() {
        *focus_request = Some(req);
    }
    for child in widget.children_mut() {
        drain_widget_queues(child, effects, events, focus_request);
    }
}

pub(crate) fn translate_menu_effects(effects: &mut [AppEffect], origin: Point) {
    for effect in effects {
        if let AppEffect::ShowMenu(_, point) = effect {
            *point = point.offset(origin.x, origin.y);
        }
    }
}

pub(crate) fn push_redraw(effects: &mut Vec<AppEffect>) {
    if !effects.contains(&AppEffect::Redraw) {
        effects.push(AppEffect::Redraw);
    }
}
