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
