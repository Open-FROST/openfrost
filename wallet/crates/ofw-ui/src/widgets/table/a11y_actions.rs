//! This module dispatches accessibility actions on [`Table`] nodes, headers and rows.

use super::Table;
use crate::access::{A11yAction, A11yResult, A11yValue, NodeId};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum A11yTarget {
    Header(usize),
    Row(u64),
}

impl Table {
    pub(super) fn perform_table_a11y(
        &mut self,
        id: NodeId,
        action: A11yAction,
        _value: Option<A11yValue>,
    ) -> A11yResult {
        self.sync_row_refs();
        if id == self.id {
            return if action == A11yAction::Focus {
                A11yResult::Handled
            } else {
                A11yResult::Unsupported
            };
        }
        let target = self.a11y_targets.borrow().get(&id).copied();
        match target {
            Some(A11yTarget::Header(col)) if action == A11yAction::Press => {
                self.perform_header_press(col)
            }
            Some(A11yTarget::Row(key)) => match self.model.row_for_key(key) {
                Some(row) if row < self.model.rows() => self.perform_row_a11y(row, action),
                _ => A11yResult::Unsupported,
            },
            _ => A11yResult::Unsupported,
        }
    }

    pub(super) fn record_target(&self, raw_id: NodeId, live_id: NodeId, target: A11yTarget) {
        let mut map = self.a11y_targets.borrow_mut();
        map.insert(raw_id, target);
        map.insert(live_id, target);
    }

    fn perform_header_press(&mut self, col: usize) -> A11yResult {
        if self.toggle_sort(col) {
            A11yResult::Handled
        } else {
            A11yResult::Unsupported
        }
    }

    fn perform_row_a11y(&mut self, row: usize, action: A11yAction) -> A11yResult {
        match action {
            A11yAction::ScrollTo => {
                self.scroll_row_into_view(row);
                self.preserve_scroll_once = true;
                A11yResult::Handled
            }
            A11yAction::Select => {
                self.select_only(row);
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
        self.scroll_row_into_view(row);
        self.preserve_scroll_once = true;
        if let Some(cb) = &mut self.on_activate {
            cb(row);
        }
        A11yResult::Handled
    }

    fn perform_row_menu(&mut self, row: usize) -> A11yResult {
        if self.on_context_menu.is_none() {
            return A11yResult::Unsupported;
        }
        self.scroll_row_into_view(row);
        self.preserve_scroll_once = true;
        let pt = self.window_origin.get().offset(0.0, self.row_local_y(row));
        if let Some(cb) = &mut self.on_context_menu {
            cb(row, pt);
        }
        A11yResult::Handled
    }
}
