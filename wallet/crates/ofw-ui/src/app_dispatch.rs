//! This module routes keyboard, pointer and focus events across the retained widget tree.

use std::collections::HashSet;

use ofw_raster::{Canvas, MAX_PIXELS, MAX_SIDE};

use crate::access::{A11yEvent, A11ySnapshot, NodeId, NodeIdMap};
use crate::event::{AppEffect, Event, Handled, Key};
use crate::focus::{collect_focus_order, modal_scope, FocusManager};
use crate::geometry::{non_neg, Point, Rect, Size};
use crate::widget::{EventCx, PointerCapture, Widget};

pub(crate) const DEFAULT_SCALE: f32 = 1.0;
const MIN_SCALE: f32 = 0.25;
const MAX_SCALE: f32 = 8.0;
const MIN_CANVAS_SIDE: u32 = 1;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Dispatch {
    NotFound,
    Handled,
    Unhandled,
}

pub(crate) fn reserve_widget_ids(widget: &dyn Widget, id_map: &mut NodeIdMap) {
    id_map.reserve_existing(widget.id());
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

pub(crate) fn route_event(
    root: &mut dyn Widget,
    focus: &mut FocusManager,
    snapshot: &A11ySnapshot,
    pointer_capture: Option<PointerCapture>,
    cx: &mut EventCx,
    ev: &Event,
) {
    match ev {
        Event::Key { .. } | Event::Text(_) | Event::ImePreedit { .. } | Event::ImeCommit(_) => {
            route_keyboard_event(root, focus, snapshot, cx, ev);
        }
        Event::MouseMove { .. } | Event::MouseUp { .. } => {
            if !pointer_capture.is_some_and(|capture| dispatch_to_capture(root, capture, cx, ev)) {
                let _ = root.event(cx, ev);
            }
        }
        _ => {
            let _ = root.event(cx, ev);
        }
    }
}

fn dispatch_to_capture(
    root: &mut dyn Widget,
    capture: PointerCapture,
    cx: &mut EventCx,
    ev: &Event,
) -> bool {
    let target = cx.id_map().resolve_live(capture.target);
    let rect = Rect::from_origin_size(capture.origin, Size::ZERO);
    dispatch_captured(root, target, rect, cx, ev)
}

fn route_keyboard_event(
    root: &mut dyn Widget,
    focus: &mut FocusManager,
    snapshot: &A11ySnapshot,
    cx: &mut EventCx,
    ev: &Event,
) {
    if matches!(
        ev,
        Event::Key {
            key: Key::Escape,
            down: true,
            ..
        }
    ) {
        dispatch_escape(root, snapshot, cx, ev);
        return;
    }
    let outcome = match focus.current() {
        Some(target) => dispatch_focused(root, target, snapshot, cx, ev),
        None => Dispatch::NotFound,
    };
    if outcome == Dispatch::Handled || try_tab_focus(root, focus, snapshot, cx, ev) {
        return;
    }
    if outcome == Dispatch::NotFound {
        let _ = dispatch_with_origin(root, snapshot, cx, ev);
    }
}

fn dispatch_escape(root: &mut dyn Widget, snapshot: &A11ySnapshot, cx: &mut EventCx, ev: &Event) {
    let scope = modal_scope(snapshot);
    let filter = scope
        .as_ref()
        .filter(|s| subtree_in_scope(root, s, cx.id_map()));
    let _ = dispatch_innermost(root, snapshot, filter, cx, ev);
}

fn try_tab_focus(
    root: &dyn Widget,
    focus: &mut FocusManager,
    snapshot: &A11ySnapshot,
    cx: &mut EventCx,
    ev: &Event,
) -> bool {
    let Event::Key {
        key: Key::Tab,
        mods,
        down: true,
    } = ev
    else {
        return false;
    };
    if mods.ctrl || mods.alt || mods.cmd {
        return false;
    }
    let order = collect_focus_order(root, Some(snapshot), cx.id_map());
    if focus.advance(&order, mods.shift) {
        cx.request_redraw();
    }
    true
}

fn dispatch_focused(
    widget: &mut dyn Widget,
    target: NodeId,
    snapshot: &A11ySnapshot,
    cx: &mut EventCx,
    ev: &Event,
) -> Dispatch {
    if cx.id_map().resolve_live(widget.id()) == target {
        return from_handled(dispatch_with_origin(widget, snapshot, cx, ev));
    }
    let mut found_unhandled = false;
    for child in widget.children_mut() {
        match dispatch_focused(child, target, snapshot, cx, ev) {
            Dispatch::NotFound => {}
            Dispatch::Handled => return Dispatch::Handled,
            Dispatch::Unhandled => {
                found_unhandled = true;
                break;
            }
        }
    }
    if found_unhandled {
        return from_handled(dispatch_with_origin(widget, snapshot, cx, ev));
    }
    Dispatch::NotFound
}

fn dispatch_with_origin(
    widget: &mut dyn Widget,
    snapshot: &A11ySnapshot,
    cx: &mut EventCx,
    ev: &Event,
) -> Handled {
    let live = cx.id_map().resolve_live(widget.id());
    let origin = snapshot
        .node(live)
        .map_or(cx.origin(), |node| node.bounds.origin());
    cx.with_origin(origin, |cx| widget.event(cx, ev))
}

fn from_handled(handled: Handled) -> Dispatch {
    match handled {
        Handled::Yes => Dispatch::Handled,
        Handled::No => Dispatch::Unhandled,
    }
}

fn dispatch_innermost(
    widget: &mut dyn Widget,
    snapshot: &A11ySnapshot,
    scope: Option<&HashSet<NodeId>>,
    cx: &mut EventCx,
    ev: &Event,
) -> Handled {
    if scope.is_some_and(|allowed| !subtree_in_scope(widget, allowed, cx.id_map())) {
        return Handled::No;
    }
    for child in widget.children_mut().into_iter().rev() {
        if dispatch_innermost(child, snapshot, scope, cx, ev).is_handled() {
            return Handled::Yes;
        }
    }
    dispatch_with_origin(widget, snapshot, cx, ev)
}

fn subtree_in_scope(widget: &dyn Widget, scope: &HashSet<NodeId>, id_map: &NodeIdMap) -> bool {
    if scope.contains(&id_map.resolve_live(widget.id())) {
        return true;
    }
    widget
        .children()
        .into_iter()
        .any(|child| subtree_in_scope(child, scope, id_map))
}

fn dispatch_captured(
    widget: &mut dyn Widget,
    target: NodeId,
    rect: Rect,
    cx: &mut EventCx,
    ev: &Event,
) -> bool {
    if cx.id_map().resolve_live(widget.id()) == target {
        let _ = cx.dispatch_child(rect, widget, ev);
        return true;
    }
    for child in widget.children_mut() {
        if dispatch_captured(child, target, rect, cx, ev) {
            return true;
        }
    }
    false
}

pub(crate) fn clamp_viewport(size: Size, scale: f32) -> Size {
    let s = f64::from(scale);
    let max_side = (f64::from(MAX_SIDE) / s).floor();
    let mut w = f64::from(non_neg(size.w)).min(max_side);
    let mut h = f64::from(non_neg(size.h)).min(max_side);
    let pw = (w * s).round().max(1.0);
    let ph = (h * s).round().max(1.0);
    let max_pixels = MAX_PIXELS as f64;
    if pw * ph > max_pixels {
        let ratio = (max_pixels / (pw * ph)).sqrt();
        w = (w * ratio).floor().max(0.0);
        h = (h * ratio).floor().max(0.0);
    }
    Size::new(w as f32, h as f32)
}

pub(crate) fn allocate_canvas(size: Size, scale: f32) -> Canvas {
    let w = (f64::from(size.w) * f64::from(scale)).round().max(1.0) as u32;
    let h = (f64::from(size.h) * f64::from(scale)).round().max(1.0) as u32;
    Canvas::new(w, h)
        .or_else(|| Canvas::new(MIN_CANVAS_SIDE, MIN_CANVAS_SIDE))
        .expect("minimum canvas allocates")
}

pub(crate) fn sanitize_scale(scale: f32) -> f32 {
    if scale.is_finite() && scale > 0.0 {
        scale.clamp(MIN_SCALE, MAX_SCALE)
    } else {
        DEFAULT_SCALE
    }
}

pub(crate) fn push_redraw(effects: &mut Vec<AppEffect>) {
    if !effects.contains(&AppEffect::Redraw) {
        effects.push(AppEffect::Redraw);
    }
}
