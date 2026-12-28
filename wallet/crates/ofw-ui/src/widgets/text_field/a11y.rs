//! This module builds accessibility nodes and handles text actions for [`TextField`].

use std::sync::OnceLock;

use super::{TextField, PAD_X};
use crate::access::{
    A11yAction, A11yBuilder, A11yNode, A11yResult, A11yValue, NodeId, Role, States,
    TextAttributeRun, TextInfo,
};
use crate::access_action::ActionInput;
use crate::fonts::measure_cells;
use crate::geometry::Rect;
use crate::render::Fonts;
use crate::theme::TextStyle;

const HALF: f32 = 0.5;
static A11Y_FONTS: OnceLock<Fonts> = OnceLock::new();

impl TextField {
    pub(crate) fn ime_info(&self, display: &TextInfo) -> TextInfo {
        TextInfo {
            selection: self.buf.active_selection(),
            caret: self.buf.active_caret(),
            marked_range: self.buf.marked_range(),
            attributes: Vec::new(),
            char_bounds: display.char_bounds.clone(),
            value: self.buf.composed_raw().to_owned(),
        }
    }

    pub(super) fn build_a11y_node(&self, builder: &mut A11yBuilder) -> NodeId {
        let bounds = builder.bounds(self.size);
        let safe = self.buf.safe_display();
        let mut node = A11yNode::new(self.id, Role::TextField, &self.name, bounds);
        if let Some(message) = self.validation_error() {
            node.description = Some(message.into());
        } else if !self.hint.is_empty() {
            node.description = Some(self.hint.clone());
        }
        node.value = Some(A11yValue::Text(safe.clone().into()));
        if let Some(desc_id) = self.described_by {
            node.relations.described_by = vec![desc_id];
        }
        self.apply_states_and_actions(&mut node);
        node.text = Some(self.build_text_info(bounds, safe));
        builder.add_leaf(node)
    }

    fn apply_states_and_actions(&self, node: &mut A11yNode) {
        if self.disabled {
            node.states.insert(States::DISABLED);
        } else {
            node.states.insert(States::FOCUSABLE);
            node.actions.focus = true;
            if self.read_only {
                node.states.insert(States::READ_ONLY);
            } else {
                node.states.insert(States::EDITABLE);
                node.actions.set_text = true;
            }
        }
        if self.required {
            node.states.insert(States::REQUIRED);
        }
        if self.invalid || self.validation_error().is_some() {
            node.states.insert(States::INVALID);
        }
    }

    fn build_text_info(&self, bounds: Rect, safe: String) -> TextInfo {
        let font = A11Y_FONTS
            .get_or_init(Fonts::bundled)
            .for_style(TextStyle::Body);
        let line_h = font.line_metrics(self.last_font_pt).height().max(0.0);
        let text_y = bounds.y + (self.validation.field_height - line_h).max(0.0) * HALF;
        let text_x = bounds.x + PAD_X - self.scroll_x;
        let (cells, _) = measure_cells(font, &safe, self.last_font_pt);
        let mut char_bounds = Vec::with_capacity(cells.len());
        let mut base = Rect::ZERO;
        for (x, w) in cells {
            if w > 0.0 {
                base = Rect::new(text_x + x, text_y, w, line_h);
            }
            char_bounds.push(base);
        }
        let marked_range = self.buf.marked_range();
        let attributes = preedit_attributes(marked_range, self.invalid);
        TextInfo {
            value: safe,
            selection: self.buf.active_selection(),
            caret: self.buf.active_caret(),
            marked_range,
            attributes,
            char_bounds,
        }
    }

    pub(super) fn perform_a11y_action(
        &mut self,
        id: NodeId,
        action: A11yAction,
        value: Option<A11yValue>,
    ) -> A11yResult {
        let input = ActionInput(action, value);
        if id != self.id {
            return A11yResult::Unsupported;
        }
        if self.disabled {
            return A11yResult::Rejected;
        }
        match &input.0 {
            A11yAction::Focus => A11yResult::Handled,
            A11yAction::SetCaret(pos) => self.a11y_set_caret(*pos),
            A11yAction::SetSelection(start, end) => self.a11y_set_selection(*start, *end),
            A11yAction::SetText => self.a11y_set_text(input.1.as_ref()),
            A11yAction::InsertText { at, text } => self.a11y_replace_text((*at, *at), text),
            A11yAction::ReplaceText { range, text } => self.a11y_replace_text(*range, text),
            A11yAction::DeleteText { range } => self.a11y_replace_text(*range, ""),
            _ => A11yResult::Unsupported,
        }
    }

    fn a11y_set_caret(&mut self, pos: usize) -> A11yResult {
        if !self.read_only && self.buf.materialize_preedit() {
            self.notify_change();
        }
        self.buf.set_caret(pos, false);
        self.sync_scroll_a11y();
        A11yResult::Handled
    }

    fn a11y_set_selection(&mut self, start: usize, end: usize) -> A11yResult {
        if !self.read_only && self.buf.materialize_preedit() {
            self.notify_change();
        }
        self.buf.set_selection(start, end);
        self.sync_scroll_a11y();
        A11yResult::Handled
    }

    fn a11y_set_text(&mut self, value: Option<&A11yValue>) -> A11yResult {
        if self.read_only {
            return A11yResult::Rejected;
        }
        let Some(A11yValue::Text(text)) = value else {
            return A11yResult::Rejected;
        };
        if !self.accept_value(text) {
            return A11yResult::Rejected;
        }
        let len = self.buf.scalar_len();
        self.buf.preedit = None;
        if self.buf.replace_range((0, len), text) {
            self.notify_change();
        }
        self.sync_scroll_a11y();
        A11yResult::Handled
    }

    fn a11y_replace_text(&mut self, range: (usize, usize), text: &str) -> A11yResult {
        if self.read_only || range.0 > range.1 || range.1 > self.buf.composed_scalar_len() {
            return A11yResult::Rejected;
        }
        if !self.accept_range(range, text) {
            return A11yResult::Rejected;
        }
        let changed = self.buf.replace_range(range, text);
        if changed {
            self.notify_change();
        }
        self.sync_scroll_a11y();
        A11yResult::Handled
    }

    pub(super) fn local_rect(&self) -> Rect {
        Rect::from_origin_size(crate::geometry::Point::ZERO, self.size)
    }

    /// `set_invalid` updates whether this field's value is marked invalid.
    pub fn set_invalid(&mut self, invalid: bool) {
        self.invalid = invalid;
    }

    pub(crate) fn set_clear_invalid_on_edit(&mut self, clear: bool) {
        self.clear_invalid_on_edit = clear;
    }

    /// Link the current hint or validation message to this field.
    pub fn set_described_by(&mut self, id: Option<NodeId>) {
        self.described_by = id;
    }

    /// Whether uncommitted text still requires a composition decision.
    pub fn has_preedit(&self) -> bool {
        self.buf.preedit.is_some()
    }

    pub(crate) fn edit_epoch(&self) -> u64 {
        self.edit_epoch
    }

    pub(crate) fn materialize_preedit(&mut self) -> bool {
        let changed = self.buf.materialize_preedit();
        if changed {
            let _ = self.notify_change();
        }
        changed
    }

    fn sync_scroll_a11y(&mut self) {
        let font = A11Y_FONTS
            .get_or_init(Fonts::bundled)
            .for_style(TextStyle::Body);
        self.sync_scroll(font, self.last_font_pt);
    }
}

fn preedit_attributes(marked: Option<(usize, usize)>, invalid: bool) -> Vec<TextAttributeRun> {
    marked
        .map(|(start, end)| TextAttributeRun {
            start,
            end,
            bold: false,
            underline: true,
            invalid,
        })
        .into_iter()
        .collect()
}
