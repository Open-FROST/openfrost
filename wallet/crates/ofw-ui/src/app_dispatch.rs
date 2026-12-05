//! This module routes keyboard, pointer and focus events across the retained widget tree.

use ofw_raster::Canvas;

use crate::access::{A11yEvent, A11ySnapshot, NodeId, NodeIdMap};
use crate::event::{AppEffect, Event, Handled, Key};
use crate::focus::{collect_focus_order, FocusManager};
use crate::geometry::{Point, Rect, Size};
use crate::widget::{EventCx, Widget};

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
) {
    effects.extend(widget.take_effects());
    events.extend(widget.take_a11y_events());
    for child in widget.children_mut() {
        drain_widget_queues(child, effects, events);
    }
}

pub(crate) fn route_event(
    root: &mut dyn Widget,
    focus: &mut FocusManager,
    snapshot: &A11ySnapshot,
    pointer_capture: Option<NodeId>,
    cx: &mut EventCx,
    ev: &Event,
) {
    match ev {
        Event::Key { .. } | Event::Text(_) | Event::ImePreedit { .. } | Event::ImeCommit(_) => {
            route_keyboard_event(root, focus, snapshot, cx, ev);
        }
        Event::MouseMove { .. } | Event::MouseUp { .. } if pointer_capture.is_some() => {
            let target = pointer_capture.unwrap();
            let origin = snapshot
                .node(target)
                .map_or(Point::ZERO, |node| node.bounds.origin());
            let rect = Rect::from_origin_size(origin, Size::ZERO);
            if !dispatch_captured(root, target, rect, cx, ev) {
                let _ = root.event(cx, ev);
            }
        }
        _ => {
            let _ = root.event(cx, ev);
        }
    }
}

fn route_keyboard_event(
    root: &mut dyn Widget,
    focus: &mut FocusManager,
    snapshot: &A11ySnapshot,
    cx: &mut EventCx,
    ev: &Event,
) {
    let outcome = match focus.current() {
        Some(target) => dispatch_focused(root, target, cx, ev),
        None => Dispatch::NotFound,
    };
    if outcome == Dispatch::Handled || try_tab_focus(root, focus, snapshot, cx, ev) {
        return;
    }
    if outcome == Dispatch::NotFound {
        if matches!(
            ev,
            Event::Key {
                key: Key::Escape,
                down: true,
                ..
            }
        ) {
            let _ = dispatch_innermost(root, cx, ev);
        } else {
            let _ = root.event(cx, ev);
        }
    }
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
    let order = collect_focus_order(root, Some(snapshot));
    if focus.advance(&order, mods.shift) {
        cx.request_redraw();
    }
    true
}

fn dispatch_focused(
    widget: &mut dyn Widget,
    target: NodeId,
    cx: &mut EventCx,
    ev: &Event,
) -> Dispatch {
    if widget.id() == target {
        return from_handled(widget.event(cx, ev));
    }
    let mut found_unhandled = false;
    for child in widget.children_mut() {
        match dispatch_focused(child, target, cx, ev) {
            Dispatch::NotFound => {}
            Dispatch::Handled => return Dispatch::Handled,
            Dispatch::Unhandled => {
                found_unhandled = true;
                break;
            }
        }
    }
    if found_unhandled {
        return from_handled(widget.event(cx, ev));
    }
    Dispatch::NotFound
}

fn from_handled(handled: Handled) -> Dispatch {
    match handled {
        Handled::Yes => Dispatch::Handled,
        Handled::No => Dispatch::Unhandled,
    }
}

fn dispatch_innermost(widget: &mut dyn Widget, cx: &mut EventCx, ev: &Event) -> Handled {
    for child in widget.children_mut().into_iter().rev() {
        if dispatch_innermost(child, cx, ev).is_handled() {
            return Handled::Yes;
        }
    }
    widget.event(cx, ev)
}

fn dispatch_captured(
    widget: &mut dyn Widget,
    target: NodeId,
    rect: Rect,
    cx: &mut EventCx,
    ev: &Event,
) -> bool {
    if widget.id() == target {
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
