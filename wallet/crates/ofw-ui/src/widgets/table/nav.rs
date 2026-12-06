//! This module manages scroll clamping, keyboard navigation and row callbacks.

use super::{Table, KEYBOARD_RESIZE_STEP};
use crate::event::{Handled, Key, Mods};
use crate::widget::EventCx;

const MAX_ROW_COORD: f64 = 1.0e12;

impl Table {
    pub(super) fn row_local_y(&self, row: usize) -> f32 {
        let offset = (f64::from(self.row_height) * row as f64 - f64::from(self.scroll_y))
            .clamp(-MAX_ROW_COORD, MAX_ROW_COORD);
        self.header_height + offset as f32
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
        let top = row_h * row as f64;
        let bottom = top + row_h;
        let scroll = f64::from(self.scroll_y);
        // Align the row top with the body top whenever the body is shorter than one row.
        let next = if body_h < row_h || top < scroll {
            top
        } else if bottom > scroll + body_h {
            (bottom - body_h).max(0.0)
        } else {
            scroll
        };
        self.scroll_y = next.clamp(0.0, f64::from(self.max_scroll_y())) as f32;
    }

    pub(super) fn on_key_down(&mut self, cx: &mut EventCx, key: Key, mods: Mods) -> Handled {
        if cx.is_focused(self.header_row_id) {
            return self.on_header_key_down(cx, key, mods);
        }
        if !cx.is_focused(self.id) {
            return Handled::No;
        }
        if is_context_menu_shortcut(key, mods) {
            return self.activate_context_menu_from_key(cx);
        }
        if key == Key::Enter && !mods.any() {
            return self.activate_current_row(cx);
        }
        if key == Key::Char('a') && mods.cmd && !mods.ctrl && !mods.alt && !mods.shift {
            return self.select_all_rows(cx);
        }
        if key == Key::Space && !mods.ctrl && !mods.alt && !mods.shift {
            return self.space_select_row(cx, mods.cmd);
        }
        self.navigate_by_key(cx, key, mods)
    }

    fn on_header_key_down(&mut self, cx: &mut EventCx, key: Key, mods: Mods) -> Handled {
        if self.columns.is_empty() {
            return Handled::No;
        }
        let last = self.columns.len() - 1;
        self.active_header = self.active_header.min(last);
        if mods.alt && !mods.ctrl && !mods.cmd && !mods.shift {
            let delta = match key {
                Key::Left => -KEYBOARD_RESIZE_STEP,
                Key::Right => KEYBOARD_RESIZE_STEP,
                _ => return Handled::No,
            };
            if self.resize_column_by(self.active_header, delta) {
                cx.request_redraw();
            }
            return Handled::Yes;
        }
        if mods.any() {
            return Handled::No;
        }
        self.handle_plain_header_key(cx, key, last)
    }

    fn handle_plain_header_key(&mut self, cx: &mut EventCx, key: Key, last: usize) -> Handled {
        match key {
            Key::Left => self.active_header = self.active_header.saturating_sub(1),
            Key::Right => self.active_header = (self.active_header + 1).min(last),
            Key::Home => self.active_header = 0,
            Key::End => self.active_header = last,
            Key::Enter | Key::Space => {
                let _ = self.toggle_sort(self.active_header);
            }
            _ => return Handled::No,
        }
        cx.request_redraw();
        Handled::Yes
    }

    fn current_action_row(&self) -> Option<usize> {
        self.resolved_active_row()
    }

    fn activate_current_row(&mut self, cx: &mut EventCx) -> Handled {
        let Some(row) = self.current_action_row() else {
            return Handled::No;
        };
        self.scroll_row_into_view(row);
        if let Some(cb) = &mut self.on_activate {
            cb(row);
        }
        cx.request_redraw();
        Handled::Yes
    }

    fn activate_context_menu_from_key(&mut self, cx: &mut EventCx) -> Handled {
        let Some(row) = self.current_action_row() else {
            return Handled::No;
        };
        self.scroll_row_into_view(row);
        let win_pt = cx.origin().offset(0.0, self.row_local_y(row));
        if let Some(cb) = &mut self.on_context_menu {
            cb(row, win_pt);
        }
        cx.request_redraw();
        Handled::Yes
    }

    fn select_all_rows(&mut self, cx: &mut EventCx) -> Handled {
        let total = self.model.rows();
        if total == 0 {
            return Handled::No;
        }
        self.selected = (0..total).map(|row| self.model.row_key(row)).collect();
        cx.request_redraw();
        Handled::Yes
    }

    fn space_select_row(&mut self, cx: &mut EventCx, toggle: bool) -> Handled {
        let Some(row) = self.current_action_row() else {
            return Handled::No;
        };
        if toggle {
            self.toggle_row_selection(row);
        } else {
            self.select_only(row);
        }
        self.scroll_row_into_view(row);
        cx.request_redraw();
        Handled::Yes
    }

    fn navigate_by_key(&mut self, cx: &mut EventCx, key: Key, mods: Mods) -> Handled {
        if mods.ctrl || mods.alt {
            return Handled::No;
        }
        let Some(next) = self.target_nav_row(key, mods.cmd) else {
            return Handled::No;
        };
        if mods.shift {
            self.extend_selection_to(next, false);
        } else {
            self.select_only(next);
        }
        self.scroll_row_into_view(next);
        cx.request_redraw();
        Handled::Yes
    }

    fn target_nav_row(&self, key: Key, cmd: bool) -> Option<usize> {
        let total = self.model.rows();
        if total == 0 {
            return None;
        }
        let last = total - 1;
        let page = ((self.body_height() / self.row_height).floor() as usize).max(1);
        let cur = self.active.map(|r| r.row.min(last));
        match (key, cmd) {
            (Key::Home, false) | (Key::Up, true) => Some(0),
            (Key::End, false) | (Key::Down, true) => Some(last),
            (Key::Up, false) => Some(cur.map_or(0, |r| r.saturating_sub(1).min(last))),
            (Key::Down, false) => Some(cur.map_or(0, |r| r.saturating_add(1).min(last))),
            (Key::PageUp, false) => Some(cur.map_or(0, |r| r.saturating_sub(page).min(last))),
            (Key::PageDown, false) => Some(cur.map_or(0, |r| r.saturating_add(page).min(last))),
            _ => None,
        }
    }
}

fn is_context_menu_shortcut(key: Key, mods: Mods) -> bool {
    let no_primary = !mods.ctrl && !mods.alt && !mods.cmd;
    no_primary && matches!((key, mods.shift), (Key::Menu, false) | (Key::F10, true))
}
