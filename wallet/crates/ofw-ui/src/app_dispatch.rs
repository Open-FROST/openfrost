//! This module routes keyboard, pointer and focus events across the retained widget tree.

use crate::access::{A11yEvent, A11ySnapshot, NodeId, NodeIdMap};
use crate::event::{AppEffect, Event, Handled, Key, MouseButton};
use crate::focus::{collect_focus_order, FocusManager};
use crate::geometry::{Point, Rect, Size};
use crate::widget::{EventCx, PointerCapture, Widget};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Dispatch {
    NotFound,
    Handled,
    Unhandled,
}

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

/// `track_held_buttons` keeps `held` in press order, so a capture that starts during a drag knows
/// which button ends the drag. A window that loses focus gets no more releases, so `held` empties.
pub(crate) fn track_held_buttons(held: &mut Vec<MouseButton>, ev: &Event) {
    match *ev {
        Event::MouseDown { button, .. } if !held.contains(&button) => held.push(button),
        Event::MouseUp { button, .. } => held.retain(|&down| down != button),
        Event::FocusWindow(false) => held.clear(),
        _ => {}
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
) -> Handled {
    if is_focus_routed(ev) {
        // Window focus goes the keyboard's way, so the focused widget can end a composition or
        // commit an edit when the window loses focus.
        return route_keyboard_event(root, focus, snapshot, cx, ev);
    }
    match ev {
        // A captured move or release goes to the capturing widget or nowhere. Hit-testing it
        // instead would hand a release to a widget that never saw the press.
        Event::MouseMove { .. } | Event::MouseUp { .. } => match pointer_capture {
            Some(capture) => dispatch_to_capture(root, capture, cx, ev),
            None => dispatch_pointer(root, cx, ev),
        },
        _ => dispatch_pointer(root, cx, ev),
    }
}

fn is_focus_routed(ev: &Event) -> bool {
    matches!(
        ev,
        Event::Key { .. }
            | Event::Text(_)
            | Event::Paste(_)
            | Event::MenuCommand(_)
            | Event::ImePreedit { .. }
            | Event::ImeCommit(_)
            | Event::ImeReplace { .. }
            | Event::FocusWindow(_)
    )
}

fn dispatch_pointer(root: &mut dyn Widget, cx: &mut EventCx, ev: &Event) -> Handled {
    if cx.routes_pointer(root) {
        root.event(cx, ev)
    } else {
        Handled::No
    }
}

fn dispatch_to_capture(
    root: &mut dyn Widget,
    capture: PointerCapture,
    cx: &mut EventCx,
    ev: &Event,
) -> Handled {
    if !capture.live {
        return Handled::No;
    }
    let target = cx.id_map().resolve_live(capture.target);
    let rect = Rect::from_origin_size(capture.origin, Size::ZERO);
    dispatch_captured(root, target, rect, cx, ev).unwrap_or(Handled::No)
}

/// `holds_widget` reports whether a widget with the raw id `target` sits in the tree.
pub(crate) fn holds_widget(widget: &dyn Widget, target: NodeId) -> bool {
    widget.id() == target
        || widget
            .children()
            .into_iter()
            .any(|child| holds_widget(child, target))
}

fn route_keyboard_event(
    root: &mut dyn Widget,
    focus: &mut FocusManager,
    snapshot: &A11ySnapshot,
    cx: &mut EventCx,
    ev: &Event,
) -> Handled {
    if is_escape_press(ev) {
        return dispatch_innermost(root, snapshot, cx, ev);
    }
    let outcome = focus.current().map_or(Dispatch::NotFound, |id| {
        dispatch_focused(root, id, snapshot, cx, ev)
    });
    if outcome == Dispatch::Handled {
        return Handled::Yes;
    }
    if let Some(tab_handled) = try_tab_focus(root, focus, snapshot, cx, ev) {
        return tab_handled;
    }
    match outcome {
        Dispatch::NotFound => dispatch_with_origin(root, snapshot, cx, ev),
        _ => Handled::No,
    }
}

fn is_escape_press(ev: &Event) -> bool {
    matches!(
        ev,
        Event::Key {
            key: Key::Escape,
            down: true,
            ..
        }
    )
}

fn try_tab_focus(
    root: &dyn Widget,
    focus: &mut FocusManager,
    snapshot: &A11ySnapshot,
    cx: &mut EventCx,
    ev: &Event,
) -> Option<Handled> {
    let Event::Key {
        key: Key::Tab,
        mods,
        down: true,
    } = ev
    else {
        return None;
    };
    if mods.ctrl || mods.alt || mods.cmd {
        return None;
    }
    let order = collect_focus_order(root, Some(snapshot), cx.id_map());
    if focus.advance(&order, mods.shift) {
        cx.request_redraw();
        Some(Handled::Yes)
    } else {
        Some(Handled::No)
    }
}

fn dispatch_focused(
    widget: &mut dyn Widget,
    target: NodeId,
    snapshot: &A11ySnapshot,
    cx: &mut EventCx,
    ev: &Event,
) -> Dispatch {
    if widget
        .focus_stops()
        .into_iter()
        .any(|id| cx.id_map().resolve_live(id) == target)
    {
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
    if !cx.takes_keys(widget) {
        return Handled::No;
    }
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

/// `dispatch_innermost` runs Escape deepest-first, so an inner overlay closes before the dialog
/// around it. While a modal is open, the walk skips every subtree that holds nothing inside it,
/// and only the widgets inside it take the key.
fn dispatch_innermost(
    widget: &mut dyn Widget,
    snapshot: &A11ySnapshot,
    cx: &mut EventCx,
    ev: &Event,
) -> Handled {
    if !cx.routes_pointer(widget) {
        return Handled::No;
    }
    for child in widget.children_mut().into_iter().rev() {
        if dispatch_innermost(child, snapshot, cx, ev).is_handled() {
            return Handled::Yes;
        }
    }
    dispatch_with_origin(widget, snapshot, cx, ev)
}

fn dispatch_captured(
    widget: &mut dyn Widget,
    target: NodeId,
    rect: Rect,
    cx: &mut EventCx,
    ev: &Event,
) -> Option<Handled> {
    if cx.id_map().resolve_live(widget.id()) == target {
        return Some(cx.dispatch_child(rect, widget, ev));
    }
    for child in widget.children_mut() {
        if let Some(handled) = dispatch_captured(child, target, rect, cx, ev) {
            return Some(handled);
        }
    }
    None
}

pub(crate) fn push_redraw(effects: &mut Vec<AppEffect>) {
    if !effects.contains(&AppEffect::Redraw) {
        effects.push(AppEffect::Redraw);
    }
}
