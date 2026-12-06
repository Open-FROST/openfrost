//! This module handles pointer events, header sorting, column resizing and scroll input on [`Table`].

use super::Table;
use crate::access::SortDirection;
use crate::event::{Cursor, Event, Handled, Mods, MouseButton};
use crate::geometry::{Point, Rect};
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
        let _ = self.reconcile_model();
        if is_pointer_event(ev) {
            self.sync_drag_capture(cx);
        }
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
            Event::FocusWindow(false) => self.on_window_blur(cx),
            _ => Handled::No,
        }
    }

    fn on_window_blur(&mut self, cx: &mut EventCx) -> Handled {
        let dragging = self.resize_drag.take().is_some();
        let owned = std::mem::take(&mut self.owns_cursor);
        if dragging || owned {
            cx.set_cursor(Cursor::Default);
        }
        Handled::No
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
        self.sort = Some((col, next_dir));
        self.model.sort(col, next_dir == SortDirection::Ascending);
        // Selection holds durable keys, so sorting reconciles row indices once.
        let _ = self.reconcile_model();
        self.scroll_active_into_view();
        true
    }

    fn sync_drag_capture(&mut self, cx: &mut EventCx) {
        let holding = cx.has_pointer_capture(self.id);
        if self.resize_drag.is_some() && !holding {
            self.resize_drag = None;
            self.owns_cursor = false;
        } else if self.resize_drag.is_none() && holding {
            cx.release_pointer();
            cx.set_cursor(Cursor::Default);
        }
    }

    fn on_mouse_move(&mut self, cx: &mut EventCx, at: Point) -> Handled {
        if let Some(drag) = self.resize_drag {
            let delta = f64::from(at.x) - f64::from(drag.start_x);
            let candidate = f64::from(drag.start_width) + delta;
            let _ = self.set_column_width(drag.col, candidate);
            self.apply_cursor(cx, Cursor::ResizeCol);
            cx.request_redraw();
            return Handled::Yes;
        }
        let cursor = self.desired_header_cursor(at);
        self.apply_cursor(cx, cursor);
        Handled::No
    }

    fn on_left_down(&mut self, cx: &mut EventCx, at: Point, mods: Mods) -> Handled {
        let bounds = Rect::from_origin_size(Point::ZERO, self.size);
        if !bounds.contains(at) {
            return Handled::No;
        }
        if at.y < self.header_height {
            let target = self.header_focus_target();
            cx.request_focus(Some(target));
            return self.on_header_press(cx, at);
        }
        if self.active_status().is_some() {
            return Handled::No;
        }
        cx.request_focus(Some(self.id));
        if let Some(row) = self.hit_body_row(at.y) {
            self.apply_row_click(row, mods);
            cx.request_redraw();
        }
        Handled::Yes
    }

    fn header_focus_target(&self) -> crate::access::NodeId {
        if self.columns.is_empty() {
            self.id
        } else {
            self.header_row_id
        }
    }

    fn apply_row_click(&mut self, row: usize, mods: Mods) {
        if mods.shift {
            self.extend_selection_to(row, mods.cmd);
        } else if mods.cmd {
            self.toggle_row_selection(row);
        } else {
            self.select_only(row);
        }
        self.scroll_row_into_view(row);
    }

    fn on_right_down(&mut self, cx: &mut EventCx, at: Point) -> Handled {
        let bounds = Rect::from_origin_size(Point::ZERO, self.size);
        if !bounds.contains(at) || at.y < self.header_height || self.active_status().is_some() {
            return Handled::No;
        }
        cx.request_focus(Some(self.id));
        if let Some(row) = self.hit_body_row(at.y) {
            let key = self.model.row_key(row);
            if !self.is_key_selected(key) {
                self.select_only(row);
            } else {
                self.set_active_row(row);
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
            self.active_header = col;
            self.resize_drag = Some(ResizeDrag {
                col,
                start_x: at.x,
                start_width: self.columns[col].width,
            });
            cx.capture_pointer(self.id);
            self.apply_cursor(cx, Cursor::ResizeCol);
            return Handled::Yes;
        }
        if let Some(col) = self.hit_header_column(at.x) {
            self.active_header = col;
            let _ = self.toggle_sort(col);
            cx.request_redraw();
        }
        Handled::Yes
    }

    fn on_left_up(&mut self, cx: &mut EventCx) -> Handled {
        if self.resize_drag.take().is_some() {
            cx.release_pointer();
            self.owns_cursor = false;
            cx.set_cursor(Cursor::Default);
            cx.request_redraw();
            return Handled::Yes;
        }
        Handled::No
    }

    fn on_scroll(&mut self, cx: &mut EventCx, at: Point, dy: f32) -> Handled {
        let bounds = Rect::from_origin_size(Point::ZERO, self.size);
        if !bounds.contains(at) || !dy.is_finite() || self.active_status().is_some() {
            return Handled::No;
        }
        let next =
            self.scroll
                .add_delta(f64::from(dy), f64::from(self.row_height), self.max_scroll());
        if !next.eq_bits(self.scroll) {
            self.scroll = next;
            self.last_layout_sort = self.sort;
            self.last_layout_rev = self.model.revision();
            self.rev_active_in_view.set(None);
            cx.request_redraw();
            return Handled::Yes;
        }
        Handled::No
    }

    fn apply_cursor(&mut self, cx: &mut EventCx, cursor: Cursor) {
        if cursor != Cursor::Default {
            self.owns_cursor = true;
            cx.set_cursor(cursor);
        } else if std::mem::take(&mut self.owns_cursor) {
            cx.set_cursor(Cursor::Default);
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
        self.hit_body_row_at(y)
    }

    fn hit_resize_edge(&self, at: Point) -> Option<usize> {
        if at.y < 0.0 || at.y >= self.header_height || !at.x.is_finite() {
            return None;
        }
        let target_x = f64::from(at.x);
        let limit = f64::from(RESIZE_GRAB_HALF_WIDTH);
        let mut edge_x = 0.0_f64;
        let mut best: Option<(usize, f64)> = None;
        for (idx, col) in self.columns.iter().enumerate() {
            edge_x += f64::from(col.width);
            let dist = (target_x - edge_x).abs();
            if dist <= limit && best.is_none_or(|(_, b)| dist < b) {
                best = Some((idx, dist));
            }
        }
        best.map(|(idx, _)| idx)
    }

    fn hit_header_column(&self, x: f32) -> Option<usize> {
        if !x.is_finite() || x < 0.0 {
            return None;
        }
        let target_x = f64::from(x);
        let mut cursor = 0.0_f64;
        for (idx, col) in self.columns.iter().enumerate() {
            let right = cursor + f64::from(col.width);
            if target_x >= cursor && target_x < right {
                return Some(idx);
            }
            cursor = right;
        }
        None
    }
}

fn is_pointer_event(ev: &Event) -> bool {
    matches!(
        ev,
        Event::MouseMove { .. }
            | Event::MouseDown { .. }
            | Event::MouseUp { .. }
            | Event::Scroll { .. }
    )
}
