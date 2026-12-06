//! This module manages row selection, scroll clamping, keyboard navigation and row callbacks.

use super::model::RowRef;
use super::Table;
use crate::event::{Handled, Key, Mods};
use crate::widget::EventCx;

const MAX_ROW_COORD: f64 = 1.0e12;

impl Table {
    pub(super) fn row_ref_at(&self, row: usize) -> Option<RowRef> {
        (row < self.model.rows()).then(|| RowRef {
            row,
            key: self.model.row_key(row),
        })
    }

    pub(super) fn resolve_row_ref(&self, rr: RowRef) -> Option<RowRef> {
        let total = self.model.rows();
        if rr.row < total && self.model.row_key(rr.row) == rr.key {
            return Some(rr);
        }
        self.model
            .row_for_key(rr.key)
            .filter(|&row| row < total)
            .map(|row| RowRef { row, key: rr.key })
    }

    pub(super) fn resolved_active_row(&self) -> Option<usize> {
        let total = self.model.rows();
        if total == 0 {
            return None;
        }
        match self.active {
            Some(prev) => Some(
                self.resolve_row_ref(prev)
                    .map_or_else(|| prev.row.min(total - 1), |rr| rr.row),
            ),
            None => Some(0),
        }
    }

    pub(super) fn sync_row_refs(&mut self) {
        let total = self.model.rows();
        self.anchor = self.anchor.and_then(|rr| self.resolve_row_ref(rr));
        if total == 0 {
            self.active = None;
            return;
        }
        self.active = match self.active {
            Some(prev) => self.resolve_row_ref(prev).or_else(|| {
                let row = prev.row.min(total - 1);
                Some(RowRef {
                    row,
                    key: self.model.row_key(row),
                })
            }),
            None => self.row_ref_at(0),
        };
    }

    pub(super) fn row_local_y(&self, row: usize) -> f32 {
        let offset = (f64::from(self.row_height) * row as f64 - f64::from(self.scroll_y))
            .clamp(-MAX_ROW_COORD, MAX_ROW_COORD);
        self.header_height + offset as f32
    }

    pub(super) fn select_only(&mut self, row: usize) {
        let Some(rr) = self.row_ref_at(row) else {
            return;
        };
        self.selected.clear();
        self.selected.insert(rr.key);
        self.active = Some(rr);
        self.anchor = Some(rr);
    }

    pub(super) fn toggle_row_selection(&mut self, row: usize) {
        let Some(rr) = self.row_ref_at(row) else {
            return;
        };
        if self.selected.remove(&rr.key) {
            if self.anchor.is_some_and(|a| a.key == rr.key) {
                self.anchor = self.last_selected_row_ref();
            }
        } else {
            self.selected.insert(rr.key);
            self.anchor = Some(rr);
        }
        self.active = Some(rr);
    }

    fn last_selected_row_ref(&self) -> Option<RowRef> {
        let total = self.model.rows();
        self.selected.iter().rev().find_map(|&key| {
            self.model
                .row_for_key(key)
                .filter(|&row| row < total)
                .map(|row| RowRef { row, key })
        })
    }

    pub(super) fn extend_selection_to(&mut self, row: usize, additive: bool) {
        let total = self.model.rows();
        if total == 0 {
            return;
        }
        let last = total - 1;
        let target = row.min(last);
        let anchor_row = self
            .anchor
            .or(self.active)
            .map_or(target, |r| r.row)
            .min(last);
        self.anchor = self.row_ref_at(anchor_row);
        if !additive {
            self.selected.clear();
        }
        for idx in anchor_row.min(target)..=anchor_row.max(target) {
            self.selected.insert(self.model.row_key(idx));
        }
        self.active = self.row_ref_at(target);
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
            (Key::Down, false) => Some(cur.map_or(0, |r| (r + 1).min(last))),
            (Key::PageUp, false) => Some(cur.map_or(0, |r| r.saturating_sub(page).min(last))),
            (Key::PageDown, false) => Some(cur.map_or(0, |r| (r + page).min(last))),
            _ => None,
        }
    }
}

fn is_context_menu_shortcut(key: Key, mods: Mods) -> bool {
    let no_primary = !mods.ctrl && !mods.alt && !mods.cmd;
    no_primary && matches!((key, mods.shift), (Key::Menu, false) | (Key::F10, true))
}
