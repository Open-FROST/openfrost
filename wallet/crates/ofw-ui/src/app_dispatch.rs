//! This module routes pointer events across the retained widget tree and hands focus-routed
//! events to the keyboard router.

use crate::access::{A11ySnapshot, NodeId};
use crate::app_keyboard::route_keyboard_event;
use crate::app_route::{along, root_record};
use crate::event::{Event, Handled, MouseButton};
use crate::event_cx::Entry;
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
            | Event::ImeUnmark
            | Event::ImePreeditRange { .. }
            | Event::ImeReplace { .. }
            | Event::FocusWindow(_)
    )
}

fn dispatch_pointer(root: &mut dyn Widget, cx: &mut EventCx, ev: &Event) -> Handled {
    match root_record(root, cx).filter(|&index| cx.routes_pointer(index)) {
        Some(index) => {
            let origin = cx.origin();
            cx.enter(Entry::of(index, root), origin, |cx| root.event(cx, ev))
        }
        None => Handled::No,
    }
}

/// `dispatch_to_capture` sends a captured move or release to the widget that holds the capture,
/// at the origin it had when it took the capture.
fn dispatch_to_capture(
    root: &mut dyn Widget,
    capture: PointerCapture,
    cx: &mut EventCx,
    ev: &Event,
) -> Handled {
    let holder = cx.records().find(capture.holder);
    let Some(holder) = holder.filter(|_| capture.live) else {
        return Handled::No;
    };
    let path = cx.records().path(holder);
    let rect = Rect::from_origin_size(capture.origin, Size::ZERO);
    let mut reach = |widget: &mut dyn Widget, index, cx: &mut EventCx| {
        cx.dispatch_record(index, rect, widget, ev)
    };
    along(root, &path, cx, &mut reach).unwrap_or(Handled::No)
}

/// `holds_widget` reports whether the widget whose raw id is `holder` sits in the tree.
pub(crate) fn holds_widget(widget: &dyn Widget, holder: NodeId) -> bool {
    widget.id() == holder
        || widget
            .children()
            .into_iter()
            .any(|child| holds_widget(child, holder))
}
