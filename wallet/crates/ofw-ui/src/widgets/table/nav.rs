//! This module manages row selection, scroll clamping, keyboard navigation and row callbacks.

use super::Table;
use crate::event::{Handled, Key, Mods};
use crate::widget::EventCx;

const MAX_ROW_COORD: f64 = 1.0e12;

impl Table {
    pub(super) fn row_local_y(&self, row: usize) -> f32 {
        let offset = (f64::from(self.row_height) * row as f64 - f64::from(self.scroll_y))
            .clamp(-MAX_ROW_COORD, MAX_ROW_COORD);
        self.header_height + offset as f32
    }

    pub(super) fn select_only(&mut self, row: usize) {
        self.selected.clear();
        self.selected.insert(row);
        self.active = Some(row);
        self.anchor = Some(row);
    }

    pub(super) fn toggle_row_selection(&mut self, row: usize) {
        if self.selected.remove(&row) {
            if self.anchor == Some(row) {
                self.anchor = self.selected.iter().next_back().copied();
            }
        } else {
            self.selected.insert(row);
            self.anchor = Some(row);
        }
        self.active = Some(row);
    }

    pub(super) fn extend_selection_to(&mut self, row: usize, additive: bool) {
        let total = self.model.rows();
        if total == 0 {
            return;
        }
        let anchor = self.anchor.or(self.active).unwrap_or(row).min(total - 1);
        self.anchor = Some(anchor);
        if !additive {
            self.selected.clear();
        }
        for idx in anchor.min(row)..=anchor.max(row) {
            self.selected.insert(idx);
        }
        self.active = Some(row);
    }

    pub(super) fn scroll_row_into_view(&mut self, row: usize) {
        let body_h = self.body_height();
        if body_h <= 0.0 || self.row_height <= 0.0 || row >= self.model.rows() {
            return;
        }
        let top = (f64::from(self.row_height) * row as f64) as f32;
        let bottom = top + self.row_height;
        if top < self.scroll_y {
            self.scroll_y = top;
        } else if bottom > self.scroll_y + body_h {
            self.scroll_y = (bottom - body_h).max(0.0);
        }
        self.scroll_y = self.scroll_y.clamp(0.0, self.max_scroll_y());
    }

    pub(super) fn on_key_down(&mut self, cx: &mut EventCx, key: Key, mods: Mods) -> Handled {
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

    fn current_action_row(&self) -> Option<usize> {
        let total = self.model.rows();
        self.active
            .or_else(|| self.selected.first().copied())
            .filter(|&r| r < total)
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
        self.selected = (0..total).collect();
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
        let cur = self.active;
        match (key, cmd) {
            (Key::Home, false) | (Key::Up, true) => Some(0),
            (Key::End, false) | (Key::Down, true) => Some(last),
            (Key::Up, false) => Some(cur.map_or(0, |r| r.saturating_sub(1))),
            (Key::Down, false) => Some(cur.map_or(0, |r| (r + 1).min(last))),
            (Key::PageUp, false) => Some(cur.map_or(0, |r| r.saturating_sub(page))),
            (Key::PageDown, false) => Some(cur.map_or(0, |r| (r + page).min(last))),
            _ => None,
        }
    }
}

fn is_context_menu_shortcut(key: Key, mods: Mods) -> bool {
    let no_primary = !mods.ctrl && !mods.alt && !mods.cmd;
    no_primary && matches!((key, mods.shift), (Key::Menu, false) | (Key::F10, true))
}
