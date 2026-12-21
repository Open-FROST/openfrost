//! Optional preflight for applications whose text fields must reject protected inputs.
use super::*;
use crate::{wipe_string, Announcement, TextField};
pub(super) type Screen = fn(&str) -> Result<(), &'static str>;

impl App {
    /// Screen typed, pasted, composed and accessibility edits before dispatch.
    /// The callback checks incoming text and the resulting bounded text field.
    /// A refusal wipes the input and announces the returned static reason.
    pub fn with_input_screen(mut self, screen: Screen) -> Self {
        self.input_screen = Some(screen);
        self
    }
    /// Screen a native callback before a host buffers it for composition.
    /// On refusal, deliver this effect and wipe the callback text.
    pub fn input_refusal(&self, text: &str) -> Option<AppEffect> {
        self.input_screen?(text).err().map(announce)
    }
    fn field(&self, id: NodeId) -> Option<&TextField> {
        fn find<'a>(root: &'a dyn Widget, id: NodeId, map: &NodeIdMap) -> Option<&'a TextField> {
            if map.resolve_live(root.id()) == id {
                return (root as &dyn std::any::Any).downcast_ref();
            }
            root.children().into_iter().find_map(|w| find(w, id, map))
        }
        find(self.root.as_ref(), id, &self.id_map)
    }
    pub(super) fn refused_event(&self, id: Option<NodeId>, ev: &Event) -> Option<AppEffect> {
        let screen = self.input_screen?;
        let text = match ev {
            // Empty marked text cancels composition without replacing the selection.
            Event::ImePreedit { text, .. } if text.is_empty() => return None,
            Event::Text(t)
            | Event::Paste(t)
            | Event::ImeCommit(t)
            | Event::ImeReplace { text: t, .. }
            | Event::ImePreedit { text: t, .. } => t,
            Event::Key {
                down: true,
                key: crate::Key::Backspace | crate::Key::Delete | crate::Key::Char('x'),
                ..
            } => "",
            _ => return None,
        };
        let result = screen(text).and_then(|()| {
            if let Some(field) = id.and_then(|i| self.field(i)) {
                field.check_event(ev, text, screen)
            } else {
                Ok(())
            }
        });
        result.err().map(announce)
    }
    /// Dispatch an accessibility action after checking any edited text.
    pub fn perform_a11y(
        &mut self,
        id: NodeId,
        mut action: A11yAction,
        mut value: Option<A11yValue>,
    ) -> (A11yResult, Vec<AppEffect>) {
        if let Some(screen) = self.input_screen {
            if let Err(reason) = self.check_action(id, &action, &value, screen) {
                if let Some(A11yValue::Text(text)) = &mut value {
                    wipe_string(text);
                }
                if let A11yAction::InsertText { text, .. } | A11yAction::ReplaceText { text, .. } =
                    &mut action
                {
                    wipe_string(text);
                }
                return (A11yResult::Rejected, vec![announce(reason)]);
            }
        }
        self.perform_checked(id, action, value)
    }
    fn check_action(
        &self,
        id: NodeId,
        action: &A11yAction,
        value: &Option<A11yValue>,
        screen: Screen,
    ) -> Result<(), &'static str> {
        if let Some(A11yValue::Text(text)) = value {
            screen(text)?;
        }
        let (range, text) = match action {
            A11yAction::InsertText { at, text } => ((*at, *at), text.as_str()),
            A11yAction::ReplaceText { range, text } => (*range, text.as_str()),
            A11yAction::DeleteText { range } => (*range, ""),
            _ => return Ok(()),
        };
        screen(text)?;
        if let Some(field) = self.field(id) {
            field.check_range(range, text, screen)?;
        }
        Ok(())
    }
}
fn announce(reason: &'static str) -> AppEffect {
    AppEffect::Announce(Announcement::assertive(reason))
}

impl App {
    /// `perform_a11y` hands an accessibility action to the widget that published the node `id`.
    /// It refuses while the window is locked.
    fn perform_checked(
        &mut self,
        id: NodeId,
        action: A11yAction,
        value: Option<A11yValue>,
    ) -> (A11yResult, Vec<AppEffect>) {
        if self.is_locked() {
            return (A11yResult::Unsupported, Vec::new());
        }
        if let Some(blocked) = check_a11y_gate(&self.snapshot, id, &action) {
            return (blocked, Vec::new());
        }
        // The first published node may be an inset panel inside the widget.
        let records = &self.build.records;
        let origin = records
            .publisher(id)
            .and_then(|index| records.get(index))
            .map_or(Point::ZERO, |record| record.origin);
        let result = self.run_a11y_action(id, origin, action.clone(), value);
        // Whatever the answer, the widget may have changed state or queued work, such as marking
        // itself invalid, so the call always drains and publishes.
        self.finish_a11y_action(id, action, result, origin)
    }
}
