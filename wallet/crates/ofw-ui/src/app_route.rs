//! This module walks the widget tree along the records of the published build, so input for a
//! node reaches the widget that owns it there and no other.

use crate::access::{A11yAction, A11yResult, A11yValue, NodeId};
use crate::access_record::Records;
use crate::widget::{EventCx, Widget};

/// `find_child` gives the child of `widget` whose raw id is `raw`.
pub(crate) fn find_child(widget: &mut dyn Widget, raw: NodeId) -> Option<&mut dyn Widget> {
    widget
        .children_mut()
        .into_iter()
        .find(|child| child.id() == raw)
}

/// `root_record` names the record of `root` in the published build, which is the first.
pub(crate) fn root_record(root: &dyn Widget, cx: &EventCx) -> Option<usize> {
    (cx.records().raw(0) == Some(root.id())).then_some(0)
}

/// `along` walks `widget` down `path`, a list of records from the root, and runs `last` on the
/// widget at its end. Each widget on the way joins the emitter chain. It gives `None` when a
/// widget on the way isn't the one its record names, so input never reaches a stranger.
pub(crate) fn along<R>(
    widget: &mut dyn Widget,
    path: &[usize],
    cx: &mut EventCx,
    last: &mut dyn FnMut(&mut dyn Widget, usize, &mut EventCx) -> R,
) -> Option<R> {
    let (&index, rest) = path.split_first()?;
    if cx.records().raw(index) != Some(widget.id()) {
        return None;
    }
    let Some(&next) = rest.first() else {
        return Some(last(widget, index, cx));
    };
    let raw = cx.records().raw(next)?;
    cx.within(index, widget.id(), |cx| {
        let child = find_child(widget, raw)?;
        along(child, rest, cx, last)
    })
}

/// `perform_along` walks `widget` down `path` and runs the action on the widget at its end, the
/// node's publisher.
pub(crate) fn perform_along(
    widget: &mut dyn Widget,
    records: &Records,
    path: &[usize],
    target: NodeId,
    action: (A11yAction, Option<A11yValue>),
) -> A11yResult {
    let Some((&index, rest)) = path.split_first() else {
        return A11yResult::Unsupported;
    };
    if records.raw(index) != Some(widget.id()) {
        return A11yResult::Unsupported;
    }
    let Some(&next) = rest.first() else {
        return widget.perform_a11y(target, action.0, action.1);
    };
    let child = records.raw(next).and_then(|raw| find_child(widget, raw));
    child.map_or(A11yResult::Unsupported, |child| {
        perform_along(child, records, rest, target, action)
    })
}
