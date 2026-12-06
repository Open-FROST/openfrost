//! This module handles pointer events, header sorting, column resizing and scroll input on [`Table`].

use std::collections::BTreeSet;

use super::Table;
use crate::access::SortDirection;
use crate::event::{Cursor, Event, Handled, Mods, MouseButton};
use crate::geometry::{non_neg, Point, Rect};
use crate::widget::EventCx;

const RESIZE_GRAB_HALF_WIDTH: f32 = 4.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct ResizeDrag {
    col: usize,
    start_x: f32,
    start_width: f32,
}

impl Table {
    pub(super) fn handle_event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        match *ev {
            Event::MouseMove { at, .. } => self.on_mouse_move(cx, at),
            Event::MouseDown {
                at, button, mods, ..
            } => self.on_mouse_down(cx, at, button, mods),
            Event::MouseUp {
                button: MouseButton::Left,
                ..
            } => self.on_left_up(cx),
            Event::Scroll { dy, at, .. } => self.on_scroll(cx, at, dy),
            Event::Key {
                key,
                mods,
                down: true,
            } => self.on_key_down(cx, key, mods),
            Event::FocusWindow(false) => {
                self.resize_drag = None;
                Handled::No
            }
            _ => Handled::No,
        }
    }

    fn on_mouse_down(
        &mut self,
        cx: &mut EventCx,
        at: Point,
        button: MouseButton,
        mods: Mods,
    ) -> Handled {
        match button {
            MouseButton::Left => self.on_left_down(cx, at, mods),
            MouseButton::Right => self.on_right_down(cx, at),
            MouseButton::Middle => Handled::No,
        }
    }

    pub(super) fn toggle_sort(&mut self, col: usize) -> bool {
        if self.columns.get(col).is_none_or(|c| !c.sortable) {
            return false;
        }
        let next_dir = match self.sort {
            Some((sc, SortDirection::Ascending)) if sc == col => SortDirection::Descending,
            _ => SortDirection::Ascending,
        };
        self.sort_preserving_keys(col, next_dir);
        true
    }

    fn sort_preserving_keys(&mut self, col: usize, dir: SortDirection) {
        let total = self.model.rows();
        let sel_keys: BTreeSet<u64> = self
            .selected
            .iter()
            .filter(|&&r| r < total)
            .map(|&r| self.model.row_key(r))
            .collect();
        let active_key = self
            .active
            .filter(|&r| r < total)
            .map(|r| self.model.row_key(r));
        let anchor_key = self
            .anchor
            .filter(|&r| r < total)
            .map(|r| self.model.row_key(r));
        self.sort = Some((col, dir));
        self.model.sort(col, dir == SortDirection::Ascending);
        self.restore_keys(&sel_keys, active_key, anchor_key);
    }

    fn restore_keys(
        &mut self,
        sel_keys: &BTreeSet<u64>,
        active_key: Option<u64>,
        anchor_key: Option<u64>,
    ) {
        self.selected.clear();
        self.active = None;
        self.anchor = None;
        for row in 0..self.model.rows() {
            let key = self.model.row_key(row);
            if sel_keys.contains(&key) {
                self.selected.insert(row);
            }
            if active_key == Some(key) && self.active.is_none() {
                self.active = Some(row);
            }
            if anchor_key == Some(key) && self.anchor.is_none() {
                self.anchor = Some(row);
            }
        }
        if self.active.is_none() && self.model.rows() > 0 {
            self.active = Some(0);
        }
    }

    fn on_mouse_move(&mut self, cx: &mut EventCx, at: Point) -> Handled {
        if let Some(drag) = self.resize_drag {
            let delta = at.x - drag.start_x;
            let min_w = non_neg(self.columns[drag.col].min_width);
            let next_w = if delta.is_finite() {
                (drag.start_width + delta).max(min_w)
            } else {
                drag.start_width
            };
            self.columns[drag.col].width = next_w;
            self.update_cursor(cx, Cursor::ResizeCol);
            cx.request_redraw();
            return Handled::Yes;
        }
        let cursor = self.desired_header_cursor(at);
        self.update_cursor(cx, cursor);
        Handled::No
    }

    fn on_left_down(&mut self, cx: &mut EventCx, at: Point, mods: Mods) -> Handled {
        let bounds = Rect::from_origin_size(Point::ZERO, self.size);
        if !bounds.contains(at) {
            return Handled::No;
        }
        cx.request_focus(Some(self.id));
        if at.y < self.header_height {
            return self.on_header_press(cx, at);
        }
        if let Some(row) = self.hit_body_row(at.y) {
            if mods.shift {
                self.extend_selection_to(row, mods.cmd);
            } else if mods.cmd {
                self.toggle_row_selection(row);
            } else {
                self.select_only(row);
            }
            self.scroll_row_into_view(row);
            cx.request_redraw();
        }
        Handled::Yes
    }

    fn on_right_down(&mut self, cx: &mut EventCx, at: Point) -> Handled {
        let bounds = Rect::from_origin_size(Point::ZERO, self.size);
        if !bounds.contains(at) || at.y < self.header_height {
            return Handled::No;
        }
        cx.request_focus(Some(self.id));
        if let Some(row) = self.hit_body_row(at.y) {
            if !self.selected.contains(&row) {
                self.select_only(row);
            } else {
                self.active = Some(row);
            }
            let win_pt = cx.origin().offset(at.x, at.y);
            if let Some(cb) = &mut self.on_context_menu {
                cb(row, win_pt);
            }
            cx.request_redraw();
        }
        Handled::Yes
    }

    fn on_header_press(&mut self, cx: &mut EventCx, at: Point) -> Handled {
        if let Some(col) = self.hit_resize_edge(at) {
            self.resize_drag = Some(ResizeDrag {
                col,
                start_x: at.x,
                start_width: self.columns[col].width,
            });
            cx.capture_pointer(self.id);
            self.update_cursor(cx, Cursor::ResizeCol);
            return Handled::Yes;
        }
        if let Some(col) = self.hit_header_column(at.x) {
            if self.toggle_sort(col) {
                cx.request_redraw();
            }
        }
        Handled::Yes
    }

    fn on_left_up(&mut self, cx: &mut EventCx) -> Handled {
        if self.resize_drag.take().is_some() {
            cx.release_pointer();
            self.update_cursor(cx, Cursor::Default);
            cx.request_redraw();
            return Handled::Yes;
        }
        Handled::No
    }

    fn on_scroll(&mut self, cx: &mut EventCx, at: Point, dy: f32) -> Handled {
        let bounds = Rect::from_origin_size(Point::ZERO, self.size);
        if !bounds.contains(at) || !dy.is_finite() {
            return Handled::No;
        }
        let next = (self.scroll_y + dy).clamp(0.0, self.max_scroll_y());
        if next.to_bits() != self.scroll_y.to_bits() {
            self.scroll_y = next;
            cx.request_redraw();
        }
        Handled::Yes
    }

    fn update_cursor(&mut self, cx: &mut EventCx, cursor: Cursor) {
        if self.hover_cursor != cursor {
            self.hover_cursor = cursor;
            cx.set_cursor(cursor);
        }
    }

    fn desired_header_cursor(&self, at: Point) -> Cursor {
        let header = Rect::new(0.0, 0.0, self.size.w, self.header_height.min(self.size.h));
        if !header.contains(at) {
            return Cursor::Default;
        }
        if self.hit_resize_edge(at).is_some() {
            return Cursor::ResizeCol;
        }
        match self.hit_header_column(at.x) {
            Some(col) if self.columns[col].sortable => Cursor::Pointer,
            _ => Cursor::Default,
        }
    }

    fn hit_body_row(&self, y: f32) -> Option<usize> {
        if !y.is_finite() || y < self.header_height || self.row_height <= 0.0 {
            return None;
        }
        let content_y = f64::from(y - self.header_height) + f64::from(self.scroll_y);
        if content_y < 0.0 {
            return None;
        }
        let row = (content_y / f64::from(self.row_height)).floor() as usize;
        (row < self.model.rows()).then_some(row)
    }

    fn hit_resize_edge(&self, at: Point) -> Option<usize> {
        if at.y < 0.0 || at.y >= self.header_height || !at.x.is_finite() {
            return None;
        }
        let mut edge_x = 0.0_f32;
        let mut best: Option<(usize, f32)> = None;
        for (idx, col) in self.columns.iter().enumerate() {
            edge_x += col.width;
            let dist = (at.x - edge_x).abs();
            if dist <= RESIZE_GRAB_HALF_WIDTH && best.is_none_or(|(_, b)| dist < b) {
                best = Some((idx, dist));
            }
        }
        best.map(|(idx, _)| idx)
    }

    fn hit_header_column(&self, x: f32) -> Option<usize> {
        if !x.is_finite() || x < 0.0 {
            return None;
        }
        let mut cursor = 0.0_f32;
        for (idx, col) in self.columns.iter().enumerate() {
            let right = cursor + col.width;
            if x >= cursor && x < right {
                return Some(idx);
            }
            cursor = right;
        }
        None
    }
}
