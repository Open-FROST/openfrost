//! This module walks the widget tree along the records of the published build, so input for a
//! node reaches the widget that owns it there and no other.

use crate::access::{A11yAction, A11yResult, A11yValue, NodeId};
use crate::access_action::ActionInput;
use crate::access_record::Records;
use crate::widget::{EventCx, Widget};

/// `child_of` gives the child of `widget`, which the record `parent` names, that the record `kid`
/// names. It takes the child in the slot of `children_mut` where the build placed it, and checks
/// its raw id there. A sibling that answers the same id therefore never stands in for it.
pub(crate) fn child_of<'w>(
    widget: &'w mut dyn Widget,
    records: &Records,
    parent: usize,
    kid: usize,
) -> Option<&'w mut dyn Widget> {
    let slot = records.slot(parent, kid)?;
    let child = widget.children_mut().into_iter().nth(slot)?;
    (records.raw(kid) == Some(child.id())).then_some(child)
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
    let records = cx.records();
    cx.within(index, widget.id(), |cx| {
        let child = child_of(widget, records, index, next)?;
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
    mut action: ActionInput,
) -> A11yResult {
    let Some((&index, rest)) = path.split_first() else {
        return A11yResult::Unsupported;
    };
    if records.raw(index) != Some(widget.id()) {
        return A11yResult::Unsupported;
    }
    let Some(&next) = rest.first() else {
        // Only SetText accepts a text value. Keep stray text under the wipe guard.
        let value =
            if action.0 != A11yAction::SetText && matches!(action.1, Some(A11yValue::Text(_))) {
                None
            } else {
                action.1.take()
            };
        let command = std::mem::replace(&mut action.0, A11yAction::Focus);
        return widget.perform_a11y(target, command, value);
    };
    let child = child_of(widget, records, index, next);
    child.map_or(A11yResult::Unsupported, |child| {
        perform_along(child, records, rest, target, action)
    })
}
