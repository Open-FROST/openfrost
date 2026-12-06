//! This module routes pointer events across the retained widget tree and hands focus-routed
//! events to the keyboard router.

use crate::access::{A11ySnapshot, NodeId, NodeIdMap};
use crate::app_keyboard::route_keyboard_event;
use crate::event::{Event, Handled, MouseButton};
use crate::focus::FocusManager;
use crate::geometry::{Rect, Size};
use crate::widget::{EventCx, PointerCapture, Widget};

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
        cx.with_widget_origin(root.id(), cx.origin(), |cx| root.event(cx, ev))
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

/// `captured_widget` returns the raw id of the widget a capture on the live id `target` reaches:
/// the first widget in tree order whose id resolves to `target`, as `dispatch_captured` finds it.
pub(crate) fn captured_widget(
    widget: &dyn Widget,
    target: NodeId,
    id_map: &NodeIdMap,
) -> Option<NodeId> {
    if id_map.resolve_live(widget.id()) == target {
        return Some(widget.id());
    }
    widget
        .children()
        .into_iter()
        .find_map(|child| captured_widget(child, target, id_map))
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
    cx.within(widget.id(), |cx| {
        widget
            .children_mut()
            .into_iter()
            .find_map(|child| dispatch_captured(child, target, rect, cx, ev))
    })
}
