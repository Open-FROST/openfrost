//! This module builds sealed accessibility nodes and handles `read_back` and navigation actions
//! for [`SecureTextField`].

use super::SecureTextField;
use crate::access::{
    A11yAction, A11yBuilder, A11yEvent, A11yNode, A11yResult, A11yValue, Announcement,
    CustomAction, NodeId, Role, States,
};
use crate::event::AppEffect;

const READ_BACK_ID: &str = "read_back";
const READ_BACK_NAME: &str = "Read character count";

impl SecureTextField {
    pub(super) fn build_a11y_node(&self, builder: &mut A11yBuilder) -> NodeId {
        let bounds = builder.bounds(self.size);
        let mut node = A11yNode::new(self.id, Role::SecureTextField, &self.name, bounds);
        // Never publish value or text. Expose only the character count in description.
        node.description = Some(count_phrase(self.buf.char_count()).into());
        if self.disabled {
            node.states.insert(States::DISABLED);
        } else {
            node.states.insert(States::FOCUSABLE);
            node.actions.focus = true;
            if self.read_only {
                node.states.insert(States::READ_ONLY);
            } else {
                node.states.insert(States::EDITABLE);
            }
            node.actions.custom.push(CustomAction {
                id: READ_BACK_ID.to_string(),
                name: READ_BACK_NAME.into(),
            });
        }
        if self.required {
            node.states.insert(States::REQUIRED);
        }
        if self.invalid {
            node.states.insert(States::INVALID);
        }
        builder.add_leaf(node)
    }

    pub(super) fn perform_a11y_action(
        &mut self,
        id: NodeId,
        action: A11yAction,
        _value: Option<A11yValue>,
    ) -> A11yResult {
        if id != self.id {
            return A11yResult::Unsupported;
        }
        if self.disabled {
            return A11yResult::Rejected;
        }
        match action {
            A11yAction::Focus => A11yResult::Handled,
            A11yAction::SetCaret(pos) => self.a11y_set_caret(pos),
            A11yAction::SetSelection(start, end) => self.a11y_set_selection(start, end),
            A11yAction::Custom(ref custom_id) if custom_id == READ_BACK_ID => self.a11y_read_back(),
            _ => A11yResult::Unsupported,
        }
    }

    fn a11y_set_caret(&mut self, pos: usize) -> A11yResult {
        let prev = (self.buf.caret, self.buf.selection());
        self.buf.set_caret(pos, false);
        self.finish_a11y_nav(prev);
        A11yResult::Handled
    }

    fn a11y_set_selection(&mut self, start: usize, end: usize) -> A11yResult {
        let prev = (self.buf.caret, self.buf.selection());
        self.buf.set_selection(start, end);
        self.finish_a11y_nav(prev);
        A11yResult::Handled
    }

    fn a11y_read_back(&mut self) -> A11yResult {
        let phrase = count_phrase(self.buf.char_count());
        let announcement = Announcement::polite(
            self.live_name
                .clone()
                .surround("", &format!(" has {phrase}.")),
        );
        self.pending_effects
            .push(AppEffect::Announce(announcement.clone()));
        self.pending_a11y
            .push(A11yEvent::Announcement(announcement));
        A11yResult::Handled
    }

    fn finish_a11y_nav(&mut self, prev: (usize, (usize, usize))) {
        self.sync_scroll_default();
        if self.buf.caret != prev.0 {
            self.pending_a11y.push(A11yEvent::CaretChanged {
                id: self.id,
                caret: self.buf.caret,
            });
        }
        let sel = self.buf.selection();
        if sel != prev.1 {
            self.pending_a11y.push(A11yEvent::SelectionTextChanged {
                id: self.id,
                selection: sel,
            });
        }
    }
}

fn count_phrase(count: usize) -> String {
    if count == 1 {
        "1 character".to_string()
    } else {
        format!("{count} characters")
    }
}
