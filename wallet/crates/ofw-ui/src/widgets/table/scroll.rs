//! This module holds `f64`-precision row-relative scroll math for [`super::Table`].

use std::ops::Range;

use super::Table;
use crate::geometry::Size;

const MAX_ROW_COORD: f64 = 1.0e12;
const VIEW_EPS: f64 = 1.0e-6;

/// `ScrollPos` stores the vertical scroll position as a top row index plus an `f64` sub-row
/// offset in logical points, avoiding float precision loss at extreme row counts.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct ScrollPos {
    pub(super) row: usize,
    pub(super) sub_y: f64,
}

impl ScrollPos {
    pub(super) const ZERO: ScrollPos = ScrollPos { row: 0, sub_y: 0.0 };

    pub(super) fn offset_f64(self, row_height: f32) -> f64 {
        self.row as f64 * f64::from(row_height) + self.sub_y
    }

    pub(super) fn eq_bits(self, other: ScrollPos) -> bool {
        self.row == other.row && self.sub_y.to_bits() == other.sub_y.to_bits()
    }

    pub(super) fn clamp_to(self, max: ScrollPos) -> ScrollPos {
        if self.row > max.row || (self.row == max.row && self.sub_y > max.sub_y) {
            max
        } else {
            self
        }
    }

    pub(super) fn add_delta(self, delta: f64, rh: f64, max: ScrollPos) -> ScrollPos {
        if !delta.is_finite() || rh <= 0.0 {
            return self.clamp_to(max);
        }
        let sum = self.sub_y + delta;
        let raw = if sum >= 0.0 {
            step_forward(self.row, sum, rh)
        } else {
            step_backward(self.row, sum, rh)
        };
        raw.clamp_to(max)
    }
}

impl Table {
    pub(super) fn max_scroll(&self) -> ScrollPos {
        max_scroll_for(
            self.model.rows(),
            f64::from(self.body_height()),
            f64::from(self.row_height),
        )
    }

    pub(super) fn visible_row_range(&self) -> Range<usize> {
        let total = self.model.rows();
        let body_h = f64::from(self.body_height());
        let rh = f64::from(self.row_height);
        if total == 0 || body_h <= 0.0 || rh <= 0.0 {
            return 0..0;
        }
        let start = self.scroll.row.min(total);
        let count = float_to_usize(((self.scroll.sub_y + body_h) / rh).ceil());
        start..start.saturating_add(count).min(total)
    }

    pub(super) fn row_rel_y(&self, row: usize) -> f64 {
        let rh = f64::from(self.row_height);
        let delta = if row >= self.scroll.row {
            (row - self.scroll.row) as f64 * rh
        } else {
            -((self.scroll.row - row) as f64 * rh)
        };
        delta - self.scroll.sub_y
    }

    pub(super) fn row_local_y(&self, row: usize) -> f32 {
        let offset = self.row_rel_y(row).clamp(-MAX_ROW_COORD, MAX_ROW_COORD);
        self.header_height + offset as f32
    }

    pub(super) fn is_row_pos_in_view(&self, row: usize) -> bool {
        let body_h = f64::from(self.body_height());
        let row_h = f64::from(self.row_height);
        if body_h <= 0.0 || row_h <= 0.0 {
            return false;
        }
        let rel_top = self.row_rel_y(row);
        if body_h < row_h {
            rel_top >= -VIEW_EPS && rel_top < body_h
        } else {
            rel_top >= -VIEW_EPS && rel_top + row_h <= body_h + VIEW_EPS
        }
    }

    pub(crate) fn reveal_body(&mut self) -> bool {
        if !self.rows_actionable() {
            return false;
        }
        let before = self.scroll;
        self.scroll_active_into_view();
        !self.scroll.eq_bits(before)
    }

    pub(super) fn scroll_active_into_view(&mut self) {
        if let Some(row) = self.resolved_active_row() {
            self.scroll_row_into_view(row);
        }
    }

    pub(super) fn scroll_row_into_view(&mut self, row: usize) {
        let body_h = f64::from(self.body_height());
        let row_h = f64::from(self.row_height);
        if body_h <= 0.0 || row_h <= 0.0 || row >= self.model.rows() {
            return;
        }
        let max = self.max_scroll();
        let next = if body_h < row_h
            || row < self.scroll.row
            || (row == self.scroll.row && self.scroll.sub_y > 0.0)
        {
            ScrollPos { row, sub_y: 0.0 }
        } else if self.row_rel_y(row) + row_h > body_h {
            scroll_for_bottom_of_row(row, body_h, row_h)
        } else {
            self.scroll
        };
        self.scroll = next.clamp_to(max);
        self.rev_active_in_view.set(None);
    }

    pub(super) fn hit_body_row_at(&self, y: f32) -> Option<usize> {
        if !y.is_finite() || y < self.header_height || self.row_height <= 0.0 {
            return None;
        }
        let rel = f64::from(y - self.header_height) + self.scroll.sub_y;
        if rel < 0.0 {
            return None;
        }
        let delta = float_to_usize((rel / f64::from(self.row_height)).floor());
        self.scroll
            .row
            .checked_add(delta)
            .filter(|&row| row < self.model.rows())
    }

    pub(super) fn active_was_visible(&self) -> bool {
        let _ = self.reconcile_model();
        if let Some(in_view) = self.rev_active_in_view.take() {
            return in_view;
        }
        self.resolved_active_row()
            .is_some_and(|row| self.is_row_pos_in_view(row))
    }

    pub(super) fn apply_layout_scroll(
        &mut self,
        prev_geom: (Size, f32, f32),
        active_in_view: bool,
        top_row: usize,
    ) {
        let row_h_changed = prev_geom.2.to_bits() != self.row_height.to_bits();
        let size_changed =
            prev_geom.0 != self.size || prev_geom.1.to_bits() != self.header_height.to_bits();
        let rev_changed = self.model.revision() != self.last_layout_rev;
        if row_h_changed {
            self.scroll = ScrollPos {
                row: top_row,
                sub_y: 0.0,
            };
        }
        self.scroll = self.scroll.clamp_to(self.max_scroll());
        if active_in_view && (row_h_changed || size_changed || rev_changed) {
            self.scroll_active_into_view();
        }
    }
}

fn step_forward(base_row: usize, sum: f64, rh: f64) -> ScrollPos {
    let steps = (sum / rh).floor();
    let mut row = base_row.saturating_add(float_to_usize(steps));
    let mut sub_y = (sum - steps * rh).max(0.0);
    if sub_y >= rh {
        row = row.saturating_add(1);
        sub_y = 0.0;
    }
    ScrollPos { row, sub_y }
}

fn step_backward(base_row: usize, sum: f64, rh: f64) -> ScrollPos {
    let back = (-sum / rh).ceil();
    let back_rows = float_to_usize(back);
    if back_rows > base_row {
        return ScrollPos::ZERO;
    }
    let mut row = base_row - back_rows;
    let mut sub_y = (sum + back * rh).max(0.0);
    if sub_y >= rh {
        row = row.saturating_add(1);
        sub_y = 0.0;
    }
    ScrollPos { row, sub_y }
}

fn max_scroll_for(total: usize, body_h: f64, rh: f64) -> ScrollPos {
    if total == 0 || body_h <= 0.0 || rh <= 0.0 {
        return ScrollPos::ZERO;
    }
    let full_rows = float_to_usize((body_h / rh).floor());
    let rem = (body_h - full_rows as f64 * rh).clamp(0.0, rh);
    if rem <= 0.0 {
        ScrollPos {
            row: total.saturating_sub(full_rows),
            sub_y: 0.0,
        }
    } else if rem >= rh {
        ScrollPos {
            row: total.saturating_sub(full_rows.saturating_add(1)),
            sub_y: 0.0,
        }
    } else if total <= full_rows {
        ScrollPos::ZERO
    } else {
        ScrollPos {
            row: total - full_rows - 1,
            sub_y: rh - rem,
        }
    }
}

fn scroll_for_bottom_of_row(row: usize, body_h: f64, rh: f64) -> ScrollPos {
    let full_rows = float_to_usize((body_h / rh).floor());
    let rem = (body_h - full_rows as f64 * rh).clamp(0.0, rh);
    if rem <= 0.0 {
        let top = if row < full_rows {
            0
        } else {
            row - full_rows + 1
        };
        ScrollPos {
            row: top,
            sub_y: 0.0,
        }
    } else if rem >= rh {
        ScrollPos {
            row: row.saturating_sub(full_rows),
            sub_y: 0.0,
        }
    } else if row < full_rows {
        ScrollPos::ZERO
    } else {
        ScrollPos {
            row: row - full_rows,
            sub_y: rh - rem,
        }
    }
}

fn float_to_usize(value: f64) -> usize {
    if !value.is_finite() || value <= 0.0 {
        0
    } else if value >= usize::MAX as f64 {
        usize::MAX
    } else {
        value as usize
    }
}
