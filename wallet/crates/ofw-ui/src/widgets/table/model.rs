//! This module defines [`Align`], [`Column`] and [`TableModel`] for [`super::Table`].

use super::Table;
use crate::geometry::non_neg;

/// This width is the narrowest allowed column width in logical points.
pub const MIN_COLUMN_WIDTH: f32 = 16.0;
/// This width is the widest allowed column width in logical points.
pub const MAX_COLUMN_WIDTH: f32 = 4096.0;
/// This step widens or narrows one column during keyboard or accessibility resizing.
pub const KEYBOARD_RESIZE_STEP: f32 = 16.0;
const MAX_COL_COORD: f64 = 1.0e12;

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

/// `TableModel` supplies logical row counts, unique durable row keys, revision numbers, cell text
/// and sorting.
///
/// Every logical row must return a unique `u64` identifier from [`TableModel::row_key`]. Each key
/// names one record for the table's life. A model that reuses an earlier key for a new record
/// transfers existing selection and active state to the new record.
///
/// [`TableModel::revision`] must return a new value whenever rows are added or removed, when row
/// order changes, when any row key changes or when cell text changes. [`Table`] caches selection,
/// active, anchor, proxy-row state and sanitized accessibility cell values per revision so
/// unchanged events, layouts and publishes avoid scanning or re-sanitizing the model.
///
/// Models hold finite in-memory collections bounded by the wallet's parser limits. `Cmd+A` costs
/// O(rows) once per user action, and a revision change with more than 64 selected keys costs one
/// model scan. A `usize::MAX`-row model is supported for scrolling and painting only.
/// The table owns its model. The owner can downcast a mutable model to
/// apply a targeted change without replacing the table or losing selection.
pub trait TableModel: std::any::Any {
    /// `rows` returns the total number of logical rows in the data source.
    fn rows(&self) -> usize;

    /// `revision` returns a version number that must change whenever the model's rows, their order,
    /// their keys or their cell text change.
    ///
    /// [`Table`] reconciles selection, active and anchor references, selected accessibility
    /// proxies and cached sanitized cell values only when this number changes. Keeping the number
    /// unchanged while the model stays steady lets events, layouts and snapshot publishes stay
    /// O(1) in row count without re-sanitizing unchanged cells.
    fn revision(&self) -> u64;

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

    /// Return a shorter form for paint when an identifier needs a middle
    /// ellipsis. Paint still sanitizes this string. The complete accessible
    /// value always comes from `cell`. Change the revision when either changes.
    fn display_cell(&self, row: usize, col: usize) -> String {
        self.cell(row, col)
    }

    /// Return the exact integer behind the cell text, such as signed satoshis.
    /// Its sanitized text is still the spoken value. A narrow cell hides the digits
    /// together. Change the revision when the integer changes.
    fn cell_integer(&self, _row: usize, _col: usize) -> Option<i64> {
        None
    }

    /// Return the reason to highlight this cell in amber. The accessible
    /// description escapes the reason. Change the revision when it changes.
    fn cell_warning(&self, _row: usize, _col: usize) -> Option<&str> {
        None
    }

    /// Representative text to keep whole in scrollable columns.
    fn column_sample(&self, _col: usize) -> String {
        String::new()
    }

    /// Use output wording for a table of coins, including change.
    fn confirmations_are_outputs(&self) -> bool {
        false
    }

    /// A confirmation count adds a clock or check to the cell and a spoken explanation.
    fn confirmations(&self, _row: usize, _col: usize) -> Option<u32> {
        None
    }

    /// `sort` reorders the model by `col` in ascending or descending order.
    fn sort(&mut self, col: usize, ascending: bool);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct RowRef {
    pub(super) row: usize,
    pub(super) key: u64,
}

impl Table {
    pub(super) fn column_left_f64(&self, col: usize) -> f64 {
        self.columns[..col].iter().map(|c| f64::from(c.width)).sum()
    }

    pub(super) fn column_x(&self, raw_x: f64) -> f32 {
        raw_x.clamp(0.0, MAX_COL_COORD) as f32 - self.horizontal.offset
    }

    fn column_min_width(&self, col: usize) -> f64 {
        f64::from(
            self.columns[col]
                .min_width
                .clamp(MIN_COLUMN_WIDTH, MAX_COLUMN_WIDTH),
        )
    }

    fn later_min_width_f64(&self, col: usize) -> f64 {
        (col + 1..self.columns.len())
            .map(|idx| self.column_min_width(idx))
            .sum()
    }

    fn columns_total_f64(&self) -> f64 {
        self.columns.iter().map(|c| f64::from(c.width)).sum()
    }

    fn all_floors_f64(&self) -> f64 {
        self.columns.len() as f64 * f64::from(MIN_COLUMN_WIDTH)
    }

    pub(super) fn floors_fit(&self) -> bool {
        self.size.w > 0.0 && f64::from(self.size.w) >= self.all_floors_f64()
    }

    /// `column_floor_and_reserve` gives `col` its smallest width and reserves space for the later
    /// columns.
    fn column_floor_and_reserve(&self, col: usize) -> (f64, f64) {
        let configured = (self.column_min_width(col), self.later_min_width_f64(col));
        // The configured minimums fail to fit when earlier columns sit above their minimums and
        // push the left edge right. This column and the reserve then use `MIN_COLUMN_WIDTH`.
        if self.column_left_f64(col) + configured.0 + configured.1 <= f64::from(self.size.w) {
            return configured;
        }
        let later = (self.columns.len() - 1 - col) as f64;
        (
            f64::from(MIN_COLUMN_WIDTH),
            later * f64::from(MIN_COLUMN_WIDTH),
        )
    }

    pub(super) fn clamp_column_width(&self, col: usize, candidate: f64) -> f32 {
        let (min_w, later) = self.column_floor_and_reserve(col);
        let max_w = if self.floors_fit() {
            let left_x = self.column_left_f64(col);
            // Reserve space for later columns so every edge stays inside while floors fit.
            let table_limit = (f64::from(self.size.w) - left_x - later).max(min_w);
            f64::from(MAX_COLUMN_WIDTH).min(table_limit)
        } else {
            f64::from(MAX_COLUMN_WIDTH)
        };
        if !candidate.is_finite() {
            return self.columns[col].width.clamp(min_w as f32, max_w as f32);
        }
        candidate.clamp(min_w, max_w) as f32
    }

    pub(super) fn shrink_columns_to_fit(&mut self) {
        let _ = self.shrink_range_to_fit(0);
    }

    fn shrink_range_to_fit(&mut self, first: usize) -> bool {
        if self.size.w <= 0.0 || first >= self.columns.len() {
            return false;
        }
        let mut changed = self.shrink_pass(first, false);
        if self.columns_total_f64() > f64::from(self.size.w) {
            changed |= self.shrink_pass(first, true);
        }
        changed
    }

    fn shrink_pass(&mut self, first: usize, to_floor: bool) -> bool {
        let mut excess = self.columns_total_f64() - f64::from(self.size.w);
        let mut changed = false;
        for idx in (first..self.columns.len()).rev() {
            if excess <= 0.0 {
                break;
            }
            let floor = if to_floor {
                f64::from(MIN_COLUMN_WIDTH)
            } else {
                self.column_min_width(idx)
            };
            let cur = f64::from(self.columns[idx].width);
            let take = (cur - floor).max(0.0).min(excess);
            if take > 0.0 {
                let next = (cur - take).max(floor) as f32;
                changed |= next.to_bits() != self.columns[idx].width.to_bits();
                self.columns[idx].width = next;
                excess -= cur - f64::from(next);
            }
        }
        changed
    }

    pub(super) fn set_column_width(&mut self, col: usize, candidate: f64) -> bool {
        if col >= self.columns.len() {
            return false;
        }
        let old = self.columns[col].width;
        // A zero or non-finite request asks for no change, such as a drag that has not moved
        // sideways yet, so it never snaps a column that sits outside its clamp range.
        if !candidate.is_finite() || candidate == f64::from(old) {
            return false;
        }
        if self.horizontal.enabled {
            return self.resize_scrolling(col, candidate);
        }
        let clamped = self.clamp_column_width(col, candidate);
        // A grow never narrows and a shrink never widens, so a clamp against the request keeps
        // the current width, which already sits inside the table.
        let against = (candidate > f64::from(old) && clamped < old)
            || (candidate < f64::from(old) && clamped > old);
        let next = if against { old } else { clamped };
        let changed = next.to_bits() != old.to_bits();
        self.columns[col].width = next;
        let shrunk = if next > old && self.floors_fit() {
            self.shrink_range_to_fit(col + 1)
        } else {
            false
        };
        changed || shrunk
    }

    pub(super) fn resize_column_by(&mut self, col: usize, delta: f32) -> bool {
        if col >= self.columns.len() {
            return false;
        }
        let candidate = f64::from(self.columns[col].width) + f64::from(delta);
        self.set_column_width(col, candidate)
    }
}
