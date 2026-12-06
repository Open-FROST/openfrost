//! This module defines [`Align`], [`Column`] and [`TableModel`] for [`super::Table`].

use crate::geometry::non_neg;

/// This width is the narrowest allowed column width in logical points.
pub const MIN_COLUMN_WIDTH: f32 = 16.0;
/// This width is the widest allowed column width in logical points.
pub const MAX_COLUMN_WIDTH: f32 = 4096.0;
/// This step widens or narrows one column during keyboard or accessibility resizing.
pub const KEYBOARD_RESIZE_STEP: f32 = 16.0;

/// `Align` sets horizontal text alignment inside a table [`Column`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    /// Text aligns against the leading left edge of the cell.
    #[default]
    Left,
    /// Text centers horizontally across the cell width.
    Center,
    /// Text aligns against the trailing right edge of the cell.
    Right,
}

/// `Column` configures the title, width bounds, alignment and sort support of one table column.
#[derive(Clone, Debug, PartialEq)]
pub struct Column {
    /// This string gives the visible header label and accessible header name.
    pub title: String,
    /// This measurement gives the current column width in logical points.
    pub width: f32,
    /// This measurement sets the smallest width allowed during column resizing.
    pub min_width: f32,
    /// This setting controls horizontal alignment of header and body text.
    pub align: Align,
    /// This flag enables sorting when the user activates the column header.
    pub sortable: bool,
}

impl Column {
    pub(super) fn sanitized(mut self) -> Column {
        self.min_width = non_neg(self.min_width).clamp(MIN_COLUMN_WIDTH, MAX_COLUMN_WIDTH);
        self.width = non_neg(self.width).clamp(self.min_width, MAX_COLUMN_WIDTH);
        self
    }
}

/// `TableModel` supplies logical row counts, unique durable row keys, cell text and sorting.
///
/// Every logical row must return a unique `u64` identifier from [`TableModel::row_key`].
pub trait TableModel {
    /// `rows` returns the total number of logical rows in the data source.
    fn rows(&self) -> usize;

    /// `row_key` returns the unique durable record identifier for logical `row`.
    fn row_key(&self, row: usize) -> u64;

    /// `row_for_key` returns the current logical row index matching `key`, when present.
    ///
    /// The default implementation scans every row in order. A large model should override this
    /// method with an indexed lookup.
    fn row_for_key(&self, key: u64) -> Option<usize> {
        (0..self.rows()).find(|&row| self.row_key(row) == key)
    }

    /// `cell` returns the complete unformatted text for logical `row` and `col`.
    fn cell(&self, row: usize, col: usize) -> String;

    /// `sort` reorders the model by `col` in ascending or descending order.
    fn sort(&mut self, col: usize, ascending: bool);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct RowRef {
    pub(super) row: usize,
    pub(super) key: u64,
}
