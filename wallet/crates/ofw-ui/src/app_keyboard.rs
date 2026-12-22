//! This module routes keyboard and focus-routed events to the focused node's owner, runs the
//! Escape walk and delivers targeted events for [`crate::App`]. Each walk follows the records of
//! the published build, so input for a node goes to the widget that owns it there.

use crate::access::{A11ySnapshot, NodeId, Role, States};
use crate::app_route::{along, child_of, root_record};
use crate::app_secure::{is_secure_node, secure_focus_stops, stops_at_secure_field};
use crate::event::{Event, Handled, Key};
use crate::event_cx::Entry;
use crate::focus::FocusManager;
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
        return root_record(root, cx).map_or(Handled::No, |index| {
            dispatch_innermost(root, index, snapshot, cx, ev)
        });
    }
    let outcome = focus.current().map_or(Dispatch::NotFound, |id| {
        dispatch_focused(root, id, snapshot, cx, ev)
    });
    if outcome == Dispatch::Handled {
        return Handled::Yes;
    }
    if let Some(tab_handled) = try_tab_focus(focus, snapshot, cx, ev) {
        return tab_handled;
    }
    match (outcome, root_record(root, cx)) {
        (Dispatch::NotFound, Some(index)) if !secure_focus_stops(focus.current(), snapshot, ev) => {
            dispatch_with_origin(root, index, snapshot, cx, ev)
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
    let order = cx.focus_order(snapshot);
    if focus.advance(&order, mods.shift) {
        cx.request_redraw_internal();
        Some(Handled::Yes)
    } else if crate::focus::modal_scope(snapshot).is_some() {
        Some(Handled::Yes)
    } else {
        Some(Handled::No)
    }
}

/// `dispatch_focused` sends `ev` to the widget that owns the focused node `target`, then bubbles
/// an unhandled event up through the widgets above it. A secure field keeps the events that
/// type text from those widgets.
fn dispatch_focused(
    root: &mut dyn Widget,
    target: NodeId,
    snapshot: &A11ySnapshot,
    cx: &mut EventCx,
    ev: &Event,
) -> Dispatch {
    let Some(owner) = cx.records().owner(target) else {
        return Dispatch::NotFound;
    };
    let path = cx.records().path(owner);
    let focused = Focused {
        target,
        snapshot,
        ev,
    };
    focused.along(root, &path, cx)
}

/// `Focused` is one event on its way to the focused node's owner.
struct Focused<'e> {
    target: NodeId,
    snapshot: &'e A11ySnapshot,
    ev: &'e Event,
}

impl Focused<'_> {
    /// `along` walks `widget` down `path` to the owner, and bubbles an unhandled outcome back up.
    fn along(&self, widget: &mut dyn Widget, path: &[usize], cx: &mut EventCx) -> Dispatch {
        let Some((&index, rest)) = path.split_first() else {
            return Dispatch::NotFound;
        };
        if cx.records().raw(index) != Some(widget.id()) {
            return Dispatch::NotFound;
        }
        let Some(&next) = rest.first() else {
            return self.at_owner(widget, index, cx);
        };
        let records = cx.records();
        let outcome = cx.within(index, widget.id(), |cx| {
            let child = child_of(widget, records, index, next);
            child.map_or(Dispatch::NotFound, |child| self.along(child, rest, cx))
        });
        match outcome {
            Dispatch::Unhandled => from_handled(self.dispatch(widget, index, cx)),
            outcome => outcome,
        }
    }

    fn at_owner(&self, widget: &mut dyn Widget, index: usize, cx: &mut EventCx) -> Dispatch {
        if self.dispatch(widget, index, cx).is_handled() {
            Dispatch::Handled
        } else if is_secure_node(self.snapshot, self.target) && stops_at_secure_field(self.ev) {
            Dispatch::Stopped
        } else {
            Dispatch::Unhandled
        }
    }

    fn dispatch(&self, widget: &mut dyn Widget, index: usize, cx: &mut EventCx) -> Handled {
        dispatch_with_origin(widget, index, self.snapshot, cx, self.ev)
    }
}

/// `dispatch_with_origin` sends `ev` to `widget`, which the record `index` names, at the origin
/// for its callbacks, when the widget takes keys.
fn dispatch_with_origin(
    widget: &mut dyn Widget,
    index: usize,
    snapshot: &A11ySnapshot,
    cx: &mut EventCx,
    ev: &Event,
) -> Handled {
    if !cx.takes_keys(index) {
        return Handled::No;
    }
    deliver_at_origin(widget, index, snapshot, cx, ev)
}

/// Popup menus and dialog sheets publish an inset panel first. Their callbacks
/// use the widget placement, just like pointer and accessibility actions.
fn deliver_at_origin(
    widget: &mut dyn Widget,
    index: usize,
    snapshot: &A11ySnapshot,
    cx: &mut EventCx,
    ev: &Event,
) -> Handled {
    let first = cx.records().first_published(index, |id| snapshot.node(id));
    let origin = match first {
        Some(node)
            if node.states.contains(States::MODAL)
                && matches!(node.role, Role::Menu | Role::Dialog | Role::AlertDialog) =>
        {
            cx.records().get(index).map_or(cx.origin(), |r| r.origin)
        }
        Some(node) => node.bounds.origin(),
        None => cx.origin(),
    };
    cx.enter(Entry::of(index, widget), origin, |cx| widget.event(cx, ev))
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
    index: usize,
    snapshot: &A11ySnapshot,
    cx: &mut EventCx,
    ev: &Event,
) -> Handled {
    if !cx.routes_pointer(index) {
        return Handled::No;
    }
    let records = cx.records();
    let inner = cx.within(index, widget.id(), |cx| {
        let mut kids = widget.children_mut().into_iter().enumerate().rev();
        kids.any(|(slot, child)| {
            let kid = records.at_slot(index, slot);
            let kid = kid.filter(|&kid| records.raw(kid) == Some(child.id()));
            kid.is_some_and(|kid| dispatch_innermost(child, kid, snapshot, cx, ev).is_handled())
        })
    });
    if inner {
        Handled::Yes
    } else {
        dispatch_with_origin(widget, index, snapshot, cx, ev)
    }
}

/// `dispatch_targeted` sends `ev` to the widget that owns the node `target`, without bubbling.
pub(crate) fn dispatch_targeted(
    root: &mut dyn Widget,
    target: NodeId,
    snapshot: &A11ySnapshot,
    cx: &mut EventCx,
    ev: &Event,
) -> Option<Handled> {
    let owner = cx.records().owner(target)?;
    dispatch_to_record(root, owner, snapshot, cx, ev)
}

/// `dispatch_to_record` sends `ev` to the widget the record `index` names, without bubbling, when
/// it takes keys.
pub(crate) fn dispatch_to_record(
    root: &mut dyn Widget,
    index: usize,
    snapshot: &A11ySnapshot,
    cx: &mut EventCx,
    ev: &Event,
) -> Option<Handled> {
    let path = cx.records().path(index);
    along(root, &path, cx, &mut |widget, index, cx| {
        dispatch_with_origin(widget, index, snapshot, cx, ev)
    })
}

/// `dispatch_cancel` sends `cancel`, the cancel of a discarded composition, to the widget `index`
/// names. It skips the reach check, so it reaches that widget behind a modal or under the lock. A
/// cancel carries no text, so it hands the widget nothing to keep.
pub(crate) fn dispatch_cancel(
    root: &mut dyn Widget,
    index: usize,
    snapshot: &A11ySnapshot,
    cx: &mut EventCx,
    cancel: &Event,
) -> Option<Handled> {
    let path = cx.records().path(index);
    along(root, &path, cx, &mut |widget, index, cx| {
        deliver_at_origin(widget, index, snapshot, cx, cancel)
    })
}
