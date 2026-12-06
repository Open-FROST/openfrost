//! This module routes keyboard and focus-routed events to the focused widget, runs the Escape walk
//! and delivers targeted events for [`crate::App`].

use crate::access::{A11ySnapshot, NodeId};
use crate::app_secure::{is_secure_node, secure_focus_stops, stops_at_secure_field};
use crate::event::{Event, Handled, Key};
use crate::focus::{collect_focus_order, FocusManager};
use crate::widget::{EventCx, Widget};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Dispatch {
    NotFound,
    Handled,
    Stopped,
    Unhandled,
}

pub(crate) fn route_keyboard_event(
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
        Dispatch::NotFound if !secure_focus_stops(focus.current(), snapshot, ev) => {
            dispatch_with_origin(root, snapshot, cx, ev)
        }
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

fn dispatch_focused_target(
    widget: &mut dyn Widget,
    target: NodeId,
    snapshot: &A11ySnapshot,
    cx: &mut EventCx,
    ev: &Event,
) -> Dispatch {
    if dispatch_with_origin(widget, snapshot, cx, ev).is_handled() {
        Dispatch::Handled
    } else if is_secure_node(snapshot, target) && stops_at_secure_field(ev) {
        Dispatch::Stopped
    } else {
        Dispatch::Unhandled
    }
}

fn dispatch_focused(
    widget: &mut dyn Widget,
    target: NodeId,
    snapshot: &A11ySnapshot,
    cx: &mut EventCx,
    ev: &Event,
) -> Dispatch {
    if owns_focus_stop(widget, target, cx) {
        return dispatch_focused_target(widget, target, snapshot, cx, ev);
    }
    let live = cx.id_map().resolve_live(widget.id());
    let outcome = cx.within(live, |cx| {
        dispatch_focused_children(widget, target, snapshot, cx, ev)
    });
    match outcome {
        Dispatch::Unhandled => from_handled(dispatch_with_origin(widget, snapshot, cx, ev)),
        outcome => outcome,
    }
}

/// `dispatch_focused_children` gives the first outcome from a child that holds `target`. An
/// unhandled outcome there bubbles the event to `widget`.
fn dispatch_focused_children(
    widget: &mut dyn Widget,
    target: NodeId,
    snapshot: &A11ySnapshot,
    cx: &mut EventCx,
    ev: &Event,
) -> Dispatch {
    for child in widget.children_mut() {
        match dispatch_focused(child, target, snapshot, cx, ev) {
            Dispatch::NotFound => {}
            outcome => return outcome,
        }
    }
    Dispatch::NotFound
}

fn dispatch_with_origin(
    widget: &mut dyn Widget,
    snapshot: &A11ySnapshot,
    cx: &mut EventCx,
    ev: &Event,
) -> Handled {
    if !cx.takes_keys(widget, snapshot) {
        return Handled::No;
    }
    let live = cx.id_map().resolve_live(widget.id());
    let origin = snapshot
        .node(live)
        .map_or(cx.origin(), |node| node.bounds.origin());
    cx.with_widget_origin(live, origin, |cx| widget.event(cx, ev))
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
    let live = cx.id_map().resolve_live(widget.id());
    let inner = cx.within(live, |cx| {
        widget
            .children_mut()
            .into_iter()
            .rev()
            .any(|child| dispatch_innermost(child, snapshot, cx, ev).is_handled())
    });
    if inner {
        Handled::Yes
    } else {
        dispatch_with_origin(widget, snapshot, cx, ev)
    }
}

pub(crate) fn dispatch_targeted(
    widget: &mut dyn Widget,
    target: NodeId,
    snapshot: &A11ySnapshot,
    cx: &mut EventCx,
    ev: &Event,
) -> Option<Handled> {
    if publishes_target(widget, target, cx) {
        return Some(dispatch_with_origin(widget, snapshot, cx, ev));
    }
    let live = cx.id_map().resolve_live(widget.id());
    cx.within(live, |cx| {
        widget
            .children_mut()
            .into_iter()
            .find_map(|child| dispatch_targeted(child, target, snapshot, cx, ev))
    })
}

/// `publishes_target` reports whether `widget` publishes `target`, either as its own node or as one
/// of its focus stops, such as a table header.
fn publishes_target(widget: &dyn Widget, target: NodeId, cx: &EventCx) -> bool {
    cx.id_map().resolve_live(widget.id()) == target || owns_focus_stop(widget, target, cx)
}

/// `owns_focus_stop` reports whether `target` is one of `widget`'s focus stops.
fn owns_focus_stop(widget: &dyn Widget, target: NodeId, cx: &EventCx) -> bool {
    widget
        .focus_stops()
        .into_iter()
        .any(|id| cx.id_map().resolve_live(id) == target)
}
