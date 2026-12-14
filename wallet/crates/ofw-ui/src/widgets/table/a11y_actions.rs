//! This module dispatches accessibility actions on [`Table`] nodes, headers and rows.

use super::{Table, KEYBOARD_RESIZE_STEP, SET_COLUMN_WIDTH_ACTION};
use crate::access::{A11yAction, A11yResult, A11yValue, NodeId};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum A11yTarget {
    Header(usize),
    Row { row: usize, key: u64 },
}

impl Table {
    pub(super) fn perform_table_a11y(
        &mut self,
        id: NodeId,
        action: A11yAction,
        _value: Option<A11yValue>,
    ) -> A11yResult {
        let _ = self.reconcile_model();
        if id == self.id {
            return self.perform_root_a11y(action);
        }
        if id == self.header_row_id {
            return match action {
                A11yAction::Focus => A11yResult::Handled,
                _ => A11yResult::Unsupported,
            };
        }
        let target = self.a11y_targets.borrow().get(&id).copied();
        match target {
            Some(A11yTarget::Header(col)) => self.perform_header_a11y(col, action),
            Some(A11yTarget::Row { row, key }) => match self.resolve_row_target(row, key) {
                Some(live_row) => self.perform_row_a11y(live_row, action),
                None => A11yResult::Unsupported,
            },
            None => A11yResult::Unsupported,
        }
    }

    fn resolve_row_target(&self, row: usize, key: u64) -> Option<usize> {
        let total = self.model.rows();
        if row < total && self.model.row_key(row) == key {
            return Some(row);
        }
        self.model.row_for_key(key).filter(|&r| r < total)
    }

    fn perform_root_a11y(&mut self, action: A11yAction) -> A11yResult {
        match action {
            A11yAction::Focus => A11yResult::Handled,
            A11yAction::ScrollTo => self.perform_root_scroll_to(),
            A11yAction::ScrollToRow(row) => self.perform_scroll_to_row(row),
            _ => A11yResult::Unsupported,
        }
    }

    fn perform_root_scroll_to(&mut self) -> A11yResult {
        if !self.rows_actionable() {
            return A11yResult::Unsupported;
        }
        let Some(row) = self.resolved_active_row() else {
            return A11yResult::Unsupported;
        };
        self.scroll_row_into_view(row);
        A11yResult::Handled
    }

    pub(super) fn record_target(&self, raw_id: NodeId, live_id: NodeId, target: A11yTarget) {
        let mut map = self.a11y_targets.borrow_mut();
        map.insert(raw_id, target);
        map.insert(live_id, target);
    }

    fn perform_header_a11y(&mut self, col: usize, action: A11yAction) -> A11yResult {
        if !self.headers_visible() {
            return A11yResult::Unsupported;
        }
        match action {
            A11yAction::Press => self.perform_header_press(col),
            A11yAction::Increment => self.perform_header_resize(col, KEYBOARD_RESIZE_STEP),
            A11yAction::Decrement => self.perform_header_resize(col, -KEYBOARD_RESIZE_STEP),
            A11yAction::Custom(ref name) if name == SET_COLUMN_WIDTH_ACTION => {
                self.perform_header_width_request(col)
            }
            _ => A11yResult::Unsupported,
        }
    }

    fn perform_header_press(&mut self, col: usize) -> A11yResult {
        if col < self.columns.len() {
            self.active_header = col;
        }
        if self.toggle_sort(col) {
            A11yResult::Handled
        } else {
            A11yResult::Unsupported
        }
    }

    fn perform_header_resize(&mut self, col: usize, delta: f32) -> A11yResult {
        if col >= self.columns.len() {
            return A11yResult::Unsupported;
        }
        self.active_header = col;
        let _ = self.resize_column_by(col, delta);
        A11yResult::Handled
    }

    fn perform_scroll_to_row(&mut self, row: usize) -> A11yResult {
        if !self.rows_actionable() {
            return A11yResult::Unsupported;
        }
        if row >= self.model.rows() {
            return A11yResult::Rejected;
        }
        self.set_active_and_anchor(row);
        self.scroll_row_into_view(row);
        A11yResult::Handled
    }

    fn perform_row_a11y(&mut self, row: usize, action: A11yAction) -> A11yResult {
        if !self.rows_actionable() {
            return A11yResult::Unsupported;
        }
        match action {
            A11yAction::ScrollTo => {
                self.set_active_and_anchor(row);
                self.scroll_row_into_view(row);
                A11yResult::Handled
            }
            A11yAction::Select => {
                self.select_only(row);
                self.scroll_row_into_view(row);
                A11yResult::Handled
            }
            A11yAction::Toggle => {
                self.toggle_row_selection(row);
                self.scroll_row_into_view(row);
                A11yResult::Handled
            }
            A11yAction::Press => self.perform_row_press(row),
            A11yAction::ShowMenu => self.perform_row_menu(row),
            _ => A11yResult::Unsupported,
        }
    }

    fn perform_row_press(&mut self, row: usize) -> A11yResult {
        if self.on_activate.is_none() {
            return A11yResult::Unsupported;
        }
        self.set_active_row(row);
        self.scroll_row_into_view(row);
        if let Some(cb) = &mut self.on_activate {
            cb(row);
        }
        A11yResult::Handled
    }

    fn perform_row_menu(&mut self, row: usize) -> A11yResult {
        if self.on_context_menu.is_none() {
            return A11yResult::Unsupported;
        }
        if !self.is_row_selected(row) {
            self.select_only(row);
        } else {
            self.set_active_row(row);
        }
        self.scroll_row_into_view(row);
        let pt = self.window_origin.get().offset(0.0, self.row_local_y(row));
        if let Some(cb) = &mut self.on_context_menu {
            cb(row, pt);
        }
        A11yResult::Handled
    }
}
