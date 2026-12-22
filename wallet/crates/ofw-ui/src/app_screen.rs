//! Native edit previews and accessibility dispatch use the published widget path.
use super::*;
use crate::{access_action::ActionInput, app_route::child_of, TextField};

impl App {
    /// Ask the focused field about a native edit before buffering it. Explicit ranges
    /// use scalar offsets in the composed text. On refusal, discard the composition
    /// and apply the returned effects. An accepted preview does not apply the edit.
    pub fn refuse_ime_edit(
        &mut self,
        text: &str,
        range: Option<(usize, usize)>,
        marked: bool,
    ) -> Option<Vec<AppEffect>> {
        if self.is_locked() {
            return None;
        }
        let records = &self.build.records;
        let path = records.path(records.owner(self.focus()?)?);
        let mut widget = self.root.as_mut();
        for pair in path.windows(2) {
            widget = child_of(widget, records, pair[0], pair[1])?;
        }
        let field = (widget as &mut dyn std::any::Any).downcast_mut::<TextField>()?;
        field
            .refuse_ime(text, range, marked)
            .then(|| self.sync_tree(false))
    }

    /// Hand an accessibility action to the widget that published the node `id`.
    /// Refuse while the window is locked.
    pub fn perform_a11y(
        &mut self,
        id: NodeId,
        mut action: A11yAction,
        value: Option<A11yValue>,
    ) -> (A11yResult, Vec<AppEffect>) {
        let blocked = if self.is_locked() {
            Some(A11yResult::Unsupported)
        } else {
            check_a11y_gate(&self.snapshot, id, &action)
        };
        if let Some(result) = blocked {
            drop(ActionInput(action, value));
            return (result, Vec::new());
        }
        let records = &self.build.records;
        let origin = records
            .publisher(id)
            .and_then(|index| records.get(index))
            .map_or(Point::ZERO, |record| record.origin);
        let input = ActionInput(take_action(&mut action), value);
        let result = self.run_a11y_action(id, origin, input);
        // A rejected edit can still change the error and queue an announcement.
        self.finish_a11y_action(id, action, result, origin)
    }
}

// Publication needs the action kind and scroll target, never a copy of inserted text.
fn take_action(action: &mut A11yAction) -> A11yAction {
    match action {
        A11yAction::InsertText { at, text } => A11yAction::InsertText {
            at: *at,
            text: std::mem::take(text),
        },
        A11yAction::ReplaceText { range, text } => A11yAction::ReplaceText {
            range: *range,
            text: std::mem::take(text),
        },
        _ => action.clone(),
    }
}

// Edits can replace a form hint or restore a queued command's recovery action.
// Other updates can produce effects during layout, so keep their normal order.
pub(super) fn pending_refusal(widget: &dyn Widget) -> bool {
    if let Some(field) = (widget as &dyn std::any::Any).downcast_ref::<TextField>() {
        return field.refusal_pending();
    }
    widget.children().into_iter().any(pending_refusal)
}
