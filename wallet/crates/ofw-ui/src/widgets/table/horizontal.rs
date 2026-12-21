//! Optional horizontal overflow for columns whose contents must stay readable.
use super::{Table, MAX_COLUMN_WIDTH};
use crate::{LayoutCx, Point, Rect, TextStyle};
use std::collections::BTreeMap;

const CELL_PADDING: f32 = 16.0;
const SORT_RESERVE: f32 = 14.0;
const SUBPIXEL_GUARD: f32 = 1.0;

#[derive(Default)]
pub(super) struct Horizontal {
    pub enabled: bool,
    pub offset: f32,
    stretch: usize,
    base: Vec<f32>,
    manual: BTreeMap<usize, f32>,
    last: Option<(f32, f32, usize)>,
}

impl Table {
    /// Preserve measured column minima and scroll horizontally when necessary.
    /// The requested flexible column takes spare space until manually resized.
    pub fn scrollable_columns(mut self, stretch: usize) -> Self {
        self.horizontal.enabled = true;
        self.horizontal.stretch = stretch;
        self.horizontal.base = self.columns.iter().map(|c| c.min_width).collect();
        self
    }

    pub(super) fn measure_columns(&mut self, cx: &LayoutCx) {
        let scale = cx.theme().text_scale;
        let state = (self.size.w, scale, self.active_header);
        if self.horizontal.last == Some(state) {
            return;
        }
        self.horizontal.last = Some(state);
        for (idx, c) in self.columns.iter_mut().enumerate() {
            let title = cx.measure_line(&c.title, TextStyle::Strong).w + SORT_RESERVE;
            let sample = self.model.column_sample(idx);
            let text = cx.measure_line(&sample, TextStyle::Body).w;
            let needed = (title.max(text) + CELL_PADDING + SUBPIXEL_GUARD).ceil();
            c.min_width = (self.horizontal.base[idx] * scale)
                .max(needed)
                .min(MAX_COLUMN_WIDTH);
            c.width = self
                .horizontal
                .manual
                .get(&idx)
                .copied()
                .unwrap_or_default()
                .max(c.min_width);
        }
        self.stretch_to_fit();
        self.reveal_column(self.active_header);
    }

    fn stretch_to_fit(&mut self) {
        let free = self.size.w - self.total_width();
        let stretch = self.horizontal.stretch;
        if free > 0.0 && !self.horizontal.manual.contains_key(&stretch) {
            if let Some(c) = self.columns.get_mut(stretch) {
                c.width = (c.width + free).min(MAX_COLUMN_WIDTH);
            }
        }
    }

    fn total_width(&self) -> f32 {
        self.columns.iter().map(|c| c.width).sum()
    }

    pub(super) fn reveal_column(&mut self, col: usize) {
        if !self.horizontal.enabled || col >= self.columns.len() {
            return;
        }
        let left = self.column_left_f64(col) as f32;
        let need = (left + self.columns[col].width - self.size.w).min(left);
        let offset = self.horizontal.offset.clamp(need, left);
        self.horizontal.offset = offset.clamp(0.0, (self.total_width() - self.size.w).max(0.0));
    }

    pub(super) fn resize_scrolling(&mut self, col: usize, width: f64) -> bool {
        let c = &mut self.columns[col];
        let next = (width as f32).clamp(c.min_width, MAX_COLUMN_WIDTH);
        if c.width == next {
            return false;
        }
        c.width = next;
        self.horizontal.manual.insert(col, next);
        self.horizontal.last = None;
        self.reveal_column(col);
        true
    }

    pub(super) fn pan(&mut self, at: Point, dx: f32) -> bool {
        if !self.horizontal.enabled || !dx.is_finite() || dx == 0.0 {
            return false;
        }
        if !Rect::from_origin_size(Point::ZERO, self.size).contains(at) {
            return false;
        }
        let limit = (self.total_width() - self.size.w).max(0.0);
        let next = (self.horizontal.offset + dx).clamp(0.0, limit);
        next != std::mem::replace(&mut self.horizontal.offset, next)
    }
}
