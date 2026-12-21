//! This module defines accessibility action sets, action commands and dispatch results.

/// `CustomAction` describes a wallet-specific action with a stable identifier and spoken name.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CustomAction {
    /// This field holds a stable programmatic identifier such as `"show_qr"`.
    pub id: String,
    /// This field holds the visible spoken name announced by screen readers.
    pub name: String,
}

/// `Actions` lists the standard and custom actions supported by an accessibility node.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Actions {
    /// This flag enables activating a button, link or menu item.
    pub press: bool,
    /// This flag enables toggling a check box or check menu item.
    pub toggle: bool,
    /// This flag enables moving keyboard focus onto the node.
    pub focus: bool,
    /// This flag enables selecting a list item, radio button or table row.
    pub select: bool,
    /// This flag enables editing text inside an editable field.
    pub set_text: bool,
    /// This flag enables writing a structured numeric or boolean value.
    pub set_value: bool,
    /// This flag enables incrementing a range or spin control.
    pub increment: bool,
    /// This flag enables decrementing a range or spin control.
    pub decrement: bool,
    /// This flag enables expanding a collapsed row, menu or disclosure.
    pub expand: bool,
    /// This flag enables collapsing an expanded row, menu or disclosure.
    pub collapse: bool,
    /// This flag enables opening a context menu for the node.
    pub show_menu: bool,
    /// This flag enables scrolling an offscreen node or table row into view.
    pub scroll_to: bool,
    /// This flag enables canceling an active dialog or menu.
    pub cancel: bool,
    /// This list holds wallet-specific custom actions exposed alongside standard actions.
    pub custom: Vec<CustomAction>,
}

impl Actions {
    /// `is_empty` reports whether neither standard nor custom actions are exposed.
    pub fn is_empty(&self) -> bool {
        self.standard_names().is_empty() && self.custom.is_empty()
    }

    /// `clear` removes every standard and custom action.
    pub fn clear(&mut self) {
        *self = Actions::default();
    }

    /// `supports` reports whether `action` is exposed in this action set.
    pub fn supports(&self, action: &A11yAction) -> bool {
        match action {
            A11yAction::Press => self.press,
            A11yAction::Toggle => self.toggle,
            A11yAction::Focus => self.focus,
            A11yAction::Select => self.select,
            A11yAction::SetText
            | A11yAction::InsertText { .. }
            | A11yAction::ReplaceText { .. }
            | A11yAction::DeleteText { .. } => self.set_text,
            A11yAction::SetValue => self.set_value,
            A11yAction::Increment => self.increment,
            A11yAction::Decrement => self.decrement,
            A11yAction::Expand => self.expand,
            A11yAction::Collapse => self.collapse,
            A11yAction::ShowMenu => self.show_menu,
            A11yAction::ScrollTo | A11yAction::ScrollToRow(_) => self.scroll_to,
            A11yAction::Cancel => self.cancel,
            A11yAction::SetCaret(_) | A11yAction::SetSelection(_, _) => self.set_text,
            A11yAction::Custom(id) => self.custom.iter().any(|item| item.id == *id),
        }
    }

    /// `standard_names` returns canonical schema names for all enabled standard actions.
    pub fn standard_names(&self) -> Vec<&'static str> {
        let entries = [
            (self.press, "press"),
            (self.toggle, "toggle"),
            (self.focus, "focus"),
            (self.select, "select"),
            (self.set_text, "set_text"),
            (self.set_value, "set_value"),
            (self.increment, "increment"),
            (self.decrement, "decrement"),
            (self.expand, "expand"),
            (self.collapse, "collapse"),
            (self.show_menu, "show_menu"),
            (self.scroll_to, "scroll_to"),
            (self.cancel, "cancel"),
        ];
        entries
            .into_iter()
            .filter_map(|(on, name)| on.then_some(name))
            .collect()
    }
}

/// `A11yAction` represents an accessibility command dispatched through
/// [`crate::Widget::perform_a11y`]. Its debug form prints `..` in place of inserted text.
#[derive(Clone, PartialEq, Eq)]
pub enum A11yAction {
    /// Activate the control.
    Press,
    /// Toggle a checked state.
    Toggle,
    /// Move keyboard focus to the node.
    Focus,
    /// Select the node.
    Select,
    /// Replace the full text value from the accompanying [`crate::A11yValue::Text`].
    SetText,
    /// Set a structured value from the accompanying [`crate::A11yValue`].
    SetValue,
    /// Step a bounded value upward.
    Increment,
    /// Step a bounded value downward.
    Decrement,
    /// Expand a collapsible item.
    Expand,
    /// Collapse an expanded item.
    Collapse,
    /// Open a context menu for the node.
    ShowMenu,
    /// Scroll the node into the visible viewport.
    ScrollTo,
    /// Scroll the logical row at this zero-based index into view on a table.
    ///
    /// A platform bridge discovers this capability on any [`crate::Role::Table`] node whose
    /// [`Actions::scroll_to`] flag is true, with the logical row count in `table_info.rows`. The
    /// action stays index-based because accessibility protocols address rows by index, and the
    /// table checks bounds when the action arrives.
    ScrollToRow(usize),
    /// Cancel an open menu or dialog.
    Cancel,
    /// This action inserts text at a Unicode scalar offset.
    InsertText {
        /// This offset gives the insertion index in Unicode scalar values.
        at: usize,
        /// This string holds the text inserted at that offset.
        text: String,
    },
    /// This action replaces a Unicode scalar range with new text.
    ReplaceText {
        /// This pair gives the inclusive start and exclusive end in Unicode scalar values.
        range: (usize, usize),
        /// This string holds the replacement text.
        text: String,
    },
    /// This action deletes a Unicode scalar range.
    DeleteText {
        /// This pair gives the inclusive start and exclusive end in Unicode scalar values.
        range: (usize, usize),
    },
    /// Move the caret to a Unicode scalar offset.
    SetCaret(usize),
    /// Update the text selection in Unicode scalar offsets.
    SetSelection(usize, usize),
    /// Invoke a named custom action by its stable identifier.
    Custom(String),
}

/// `A11yResult` reports the outcome of dispatching an [`A11yAction`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum A11yResult {
    /// The target handled the action.
    Handled,
    /// The target does not recognize or expose the action.
    Unsupported,
    /// The target rejected the action due to disabled, inaccessible or invalid state.
    Rejected,
}

/// Keep owned text guarded through early returns and validator unwinds.
pub(crate) struct ActionInput(pub A11yAction, pub Option<crate::A11yValue>);

impl Drop for ActionInput {
    fn drop(&mut self) {
        if let Some(crate::A11yValue::Text(text)) = &mut self.1 {
            crate::wipe_string(text);
        }
        if let A11yAction::InsertText { text, .. } | A11yAction::ReplaceText { text, .. } =
            &mut self.0
        {
            crate::wipe_string(text);
        }
    }
}
