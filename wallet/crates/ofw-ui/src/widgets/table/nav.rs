//! This module manages keyboard navigation and row callbacks for [`Table`].

use super::{Table, KEYBOARD_RESIZE_STEP};
use crate::event::{Handled, Key, Mods};
use crate::widget::EventCx;

impl Table {
    pub(super) fn on_key_down(&mut self, cx: &mut EventCx, key: Key, mods: Mods) -> Handled {
        if cx.is_focused(self, self.header_row_id) {
            if self.pan_header(key, mods) {
                cx.request_redraw(self);
                return Handled::Yes;
            }
            return self.on_header_key_down(cx, key, mods);
        }
        if !cx.is_focused(self, self.id) || self.active_status().is_some() {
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

    fn pan_header(&mut self, key: Key, mods: Mods) -> bool {
        if !mods.shift || mods.alt || mods.cmd || mods.ctrl {
            return false;
        }
        let direction = match key {
            Key::Left => -1.,
            Key::Right => 1.,
            _ => return false,
        };
        self.pan_column(direction)
    }

    fn on_header_key_down(&mut self, cx: &mut EventCx, key: Key, mods: Mods) -> Handled {
        if self.columns.is_empty() {
            return Handled::No;
        }
        let last = self.columns.len() - 1;
        self.active_header = self.active_header.min(last);
        if is_context_menu_shortcut(key, mods) {
            return self.request_header_width_from_key(cx);
        }
        if mods.alt && !mods.ctrl && !mods.cmd && !mods.shift {
            let delta = match key {
                Key::Left => -KEYBOARD_RESIZE_STEP,
                Key::Right => KEYBOARD_RESIZE_STEP,
                _ => return Handled::No,
            };
            if self.resize_column_by(self.active_header, delta) {
                self.reveal_column(self.active_header);
                cx.request_redraw(self);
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
        if matches!(key, Key::Left | Key::Right | Key::Home | Key::End) {
            self.reveal_column(self.active_header);
        }
        cx.request_redraw(self);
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
        cx.request_redraw(self);
        Handled::Yes
    }

    fn activate_context_menu_from_key(&mut self, cx: &mut EventCx) -> Handled {
        let Some(row) = self.current_action_row() else {
            return Handled::No;
        };
        self.scroll_row_into_view(row);
        if self.on_context_menu.is_some() && !self.is_row_selected(row) {
            self.select_only(row);
        }
        let win_pt = cx.origin().offset(0.0, self.row_local_y(row));
        if let Some(cb) = &mut self.on_context_menu {
            cb(row, win_pt);
        }
        cx.request_redraw(self);
        Handled::Yes
    }

    fn select_all_rows(&mut self, cx: &mut EventCx) -> Handled {
        if !self.select_all_live() {
            return Handled::No;
        }
        cx.request_redraw(self);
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
        cx.request_redraw(self);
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
        cx.request_redraw(self);
        Handled::Yes
    }

    fn target_nav_row(&self, key: Key, cmd: bool) -> Option<usize> {
        let total = self.model.rows();
        if total == 0 {
            return None;
        }
        let last = total - 1;
        let page = ((self.body_height() / self.row_height).floor() as usize).max(1);
        let cur = self.resolved_active_row();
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
