//! This module holds [`Table`] getters and the numeric column-width dialog hooks.

use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};

use super::Table;
use crate::access::{A11yResult, NodeId, SortDirection};
use crate::event::Handled;
use crate::widget::EventCx;
use crate::widgets::table::TableModel;

/// This custom accessibility action identifier requests the numeric column-width dialog on a
/// [`Table`] column header.
pub const SET_COLUMN_WIDTH_ACTION: &str = "set_column_width";

const EMPTY_TABLE_STATUS: &str = "No rows";

impl Table {
    /// Return the live selection size without allocating a list of keys.
    pub fn selection_count(&self) -> usize {
        self.reconcile_model();
        self.selection.borrow().selected_len()
    }

    /// `on_header_width_request` registers a callback receiving column index and width in logical
    /// points when `Menu`, `Shift+F10` or `set_column_width` requests resizing.
    pub fn on_header_width_request(mut self, callback: impl FnMut(usize, f32) + 'static) -> Table {
        self.on_header_width_request = Some(Box::new(callback));
        self
    }

    /// Install a width editor on a table already mounted in a window.
    pub fn set_header_width_request(&mut self, callback: impl FnMut(usize, f32) + 'static) {
        self.on_header_width_request = Some(Box::new(callback));
    }

    /// The measured column, including the current width and resize floor.
    pub fn column(&self, col: usize) -> Option<&super::Column> {
        self.columns.get(col)
    }

    /// `active_header` returns the active column header index, or `0` when the table has no
    /// columns.
    pub fn active_header(&self) -> usize {
        if self.columns.is_empty() {
            0
        } else {
            self.active_header.min(self.columns.len() - 1)
        }
    }

    /// `header_row_id` returns the stable [`NodeId`] of the focusable column header row.
    pub const fn header_row_id(&self) -> NodeId {
        self.header_row_id
    }

    /// `set_column_width_points` resizes column `col` to `width` logical points, enforcing
    /// [`super::MIN_COLUMN_WIDTH`], [`super::MAX_COLUMN_WIDTH`] and table fit rules.
    pub fn set_column_width_points(&mut self, col: usize, width: f32) -> bool {
        self.set_column_width(col, f64::from(width))
    }

    /// `column_widths` returns the current width of every column in logical points.
    pub fn column_widths(&self) -> Vec<f32> {
        self.columns.iter().map(|col| col.width).collect()
    }

    /// `header_height` returns the laid-out height of the sticky header row in logical points.
    pub fn header_height(&self) -> f32 {
        self.header_height
    }

    /// `row_height` returns the laid-out height of one body row in logical points.
    pub fn row_height(&self) -> f32 {
        self.row_height
    }

    /// `sort_state` returns the active sorted column index and sort direction, if any.
    pub fn sort_state(&self) -> Option<(usize, SortDirection)> {
        self.sort
    }

    /// `scroll_offset` returns the vertical scroll offset in logical points.
    pub fn scroll_offset(&self) -> f64 {
        self.scroll.offset_f64(self.row_height)
    }

    /// `model` returns a shared reference to the underlying [`TableModel`].
    pub fn model(&self) -> &dyn TableModel {
        self.model.as_ref()
    }

    /// `model_mut` returns a mutable reference to the underlying [`TableModel`].
    pub fn model_mut(&mut self) -> &mut dyn TableModel {
        self.model.as_mut()
    }

    pub(super) fn body_height(&self) -> f32 {
        (self.size.h - self.header_height).max(0.0)
    }

    pub(super) fn body_visible(&self) -> bool {
        !self.size.is_empty() && self.body_height() > 0.0
    }

    /// `headers_visible` reports whether the header strip shows. A table of zero size paints no
    /// header, so its headers take no action.
    pub(super) fn headers_visible(&self) -> bool {
        !self.size.is_empty() && self.header_height.min(self.size.h) > 0.0
    }

    /// `rows_actionable` reports whether row commands may run. A status message or a hidden body
    /// leaves no row to act on, even before the next publish removes the rows.
    pub(super) fn rows_actionable(&self) -> bool {
        self.active_status().is_none() && self.body_visible()
    }

    pub(super) fn active_status(&self) -> Option<&str> {
        if let Some((status, _)) = &self.status {
            Some(status)
        } else if self.model.rows() == 0 {
            Some(EMPTY_TABLE_STATUS)
        } else {
            None
        }
    }

    pub(super) fn request_header_width_from_key(&mut self, cx: &mut EventCx) -> Handled {
        if self.columns.is_empty() || self.on_header_width_request.is_none() {
            return Handled::No;
        }
        let col = self.active_header();
        self.invoke_header_width_request(col);
        cx.request_layout(self);
        Handled::Yes
    }

    pub(super) fn perform_header_width_request(&mut self, col: usize) -> A11yResult {
        if col >= self.columns.len() || self.on_header_width_request.is_none() {
            return A11yResult::Unsupported;
        }
        self.active_header = col;
        self.invoke_header_width_request(col);
        A11yResult::Handled
    }

    fn invoke_header_width_request(&mut self, col: usize) {
        let Some(mut cb) = self.on_header_width_request.take() else {
            return;
        };
        let width = self.columns[col].width;
        let res = catch_unwind(AssertUnwindSafe(|| cb(col, width)));
        self.on_header_width_request = Some(cb);
        if let Err(payload) = res {
            resume_unwind(payload);
        }
    }
}
