//! This module handles keyboard, pointer and wheel scroll navigation for [`super::Menu`].

use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};

use super::actions::{
    entry_at, entry_command_id, find_shortcut_entry, first_selectable_at, is_selectable_at,
    MAX_SUBMENU_DEPTH,
};
use super::{Menu, MenuCommandOut};
use crate::event::{Cursor, Event, Handled, Key, MenuEntry, Mods, MouseButton};
use crate::geometry::Point;
use crate::widget::EventCx;

impl Menu {
    pub(super) fn handle_event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        if !cx.runs_for(self) {
            return Handled::No;
        }
        match *ev {
            Event::MouseMove { at, .. } => self.on_mouse_move(cx, at),
            Event::MouseDown {
                at,
                button: MouseButton::Left,
                ..
            } => self.on_left_down(cx, at),
            Event::Scroll { dy, at, .. } => self.on_scroll(cx, at, dy),
            Event::Key {
                key,
                mods,
                down: true,
            } => self.on_key_down(cx, super::actions::menu_key(key), mods),
            _ => Handled::No,
        }
    }

    fn on_scroll(&mut self, cx: &mut EventCx, at: Point, dy: f32) -> Handled {
        let Some(depth) = self.hit_panel_depth(at) else {
            return Handled::No;
        };
        if !dy.is_finite() {
            return Handled::No;
        }
        let panel = &self.panels[depth];
        let max_s = (panel.content_h - panel.rect.h).max(0.0);
        if depth >= self.scroll_ys.len() {
            return Handled::No;
        }
        let next = (self.scroll_ys[depth] + dy).clamp(0.0, max_s);
        if next.to_bits() == self.scroll_ys[depth].to_bits() {
            return Handled::No;
        }
        self.scroll_ys[depth] = next;
        self.scroll_to_active = false;
        cx.request_layout(self);
        Handled::Yes
    }

    fn on_mouse_move(&mut self, cx: &mut EventCx, at: Point) -> Handled {
        let Some(path) = self.hit_path(at) else {
            return Handled::No;
        };
        let Some(entry) = entry_at(&self.spec, &path) else {
            return Handled::No;
        };
        let depth = path.len().saturating_sub(1);
        if is_selectable_at(entry, depth) {
            cx.set_cursor(self, Cursor::Pointer);
            let is_ancestor =
                self.active_path.len() > path.len() && self.active_path.starts_with(&path);
            if !is_ancestor && self.active_path != path {
                self.active_path = path;
                self.scroll_to_active = false;
                cx.request_layout(self);
            }
        } else if !matches!(entry, MenuEntry::Separator) {
            cx.set_cursor(self, Cursor::NotAllowed);
        }
        Handled::No
    }

    fn on_left_down(&mut self, cx: &mut EventCx, at: Point) -> Handled {
        let Some(path) = self.hit_path(at) else {
            return bool_handled(self.contains_point(at));
        };
        let Some(entry) = entry_at(&self.spec, &path).cloned() else {
            return Handled::Yes;
        };
        let depth = path.len().saturating_sub(1);
        if !is_selectable_at(&entry, depth) {
            return Handled::Yes;
        }
        self.active_path = path;
        self.scroll_to_active = true;
        let keeps_open = !self.modal_popup.get() || matches!(entry, MenuEntry::Submenu { .. });
        if keeps_open {
            cx.request_focus(self, Some(self.id));
        }
        self.activate_entry(cx, &entry);
        Handled::Yes
    }

    fn on_key_down(&mut self, cx: &mut EventCx, key: Key, mods: Mods) -> Handled {
        if key == Key::Escape {
            return self.handle_escape(cx);
        }
        let modal = self.modal_popup.get();
        if key == Key::Tab && modal && !mods.ctrl && !mods.alt && !mods.cmd {
            self.close_requested = true;
            cx.request_layout(self);
            return Handled::Yes;
        }
        if !cx.is_focused(self, self.id) {
            return Handled::No;
        }
        if let Some(entry) = find_shortcut_entry(&self.spec, 0, key, mods) {
            self.activate_entry(cx, &entry);
            return Handled::Yes;
        }
        if mods.any() {
            return Handled::No;
        }
        self.dispatch_nav_key(cx, key)
    }

    fn handle_escape(&mut self, cx: &mut EventCx) -> Handled {
        if self.active_path.len() > 1 {
            let _ = self.active_path.pop();
            self.scroll_to_active = true;
            cx.request_layout(self);
            return Handled::Yes;
        }
        if self.modal_popup.get() {
            self.close_requested = true;
            cx.request_layout(self);
            return Handled::Yes;
        }
        Handled::No
    }

    fn dispatch_nav_key(&mut self, cx: &mut EventCx, key: Key) -> Handled {
        self.ensure_valid_active();
        match key {
            Key::Up => self.step_active(cx, false),
            Key::Down => self.step_active(cx, true),
            Key::Home => self.jump_active(cx, false),
            Key::End => self.jump_active(cx, true),
            Key::Right => self.expand_active(cx),
            Key::Left => self.collapse_active(cx),
            Key::Enter | Key::Space => self.activate_active(cx),
            _ => Handled::No,
        }
    }

    fn step_active(&mut self, cx: &mut EventCx, forward: bool) -> Handled {
        let Some((items, cur, depth)) = self.current_level() else {
            return bool_handled(self.modal_popup.get());
        };
        let next = if forward {
            ((cur + 1)..items.len()).find(|&i| is_selectable_at(&items[i], depth))
        } else {
            (0..cur).rev().find(|&i| is_selectable_at(&items[i], depth))
        };
        if let Some(idx) = next {
            if let Some(last) = self.active_path.last_mut() {
                *last = idx;
            }
        }
        self.scroll_to_active = true;
        cx.request_layout(self);
        Handled::Yes
    }

    fn jump_active(&mut self, cx: &mut EventCx, to_end: bool) -> Handled {
        let Some((items, _, depth)) = self.current_level() else {
            return bool_handled(self.modal_popup.get());
        };
        let next = if to_end {
            items.iter().rposition(|e| is_selectable_at(e, depth))
        } else {
            items.iter().position(|e| is_selectable_at(e, depth))
        };
        if let Some(idx) = next {
            if let Some(last) = self.active_path.last_mut() {
                *last = idx;
            }
        }
        self.scroll_to_active = true;
        cx.request_layout(self);
        Handled::Yes
    }

    fn expand_active(&mut self, cx: &mut EventCx) -> Handled {
        if self.active_path.len() >= MAX_SUBMENU_DEPTH {
            return Handled::Yes;
        }
        let Some(MenuEntry::Submenu { spec, .. }) = entry_at(&self.spec, &self.active_path) else {
            return Handled::Yes;
        };
        if let Some(first) = first_selectable_at(spec, self.active_path.len()) {
            self.active_path.push(first);
            self.scroll_to_active = true;
            cx.request_layout(self);
        }
        Handled::Yes
    }

    fn collapse_active(&mut self, cx: &mut EventCx) -> Handled {
        if self.active_path.len() > 1 {
            let _ = self.active_path.pop();
            self.scroll_to_active = true;
            cx.request_layout(self);
        }
        Handled::Yes
    }

    fn activate_active(&mut self, cx: &mut EventCx) -> Handled {
        let Some(entry) = entry_at(&self.spec, &self.active_path).cloned() else {
            return bool_handled(self.modal_popup.get());
        };
        let depth = self.active_path.len().saturating_sub(1);
        if !is_selectable_at(&entry, depth) {
            return Handled::Yes;
        }
        self.activate_entry(cx, &entry);
        Handled::Yes
    }

    fn activate_entry(&mut self, cx: &mut EventCx, entry: &MenuEntry) {
        if matches!(entry, MenuEntry::Submenu { .. }) {
            let _ = self.expand_active(cx);
            return;
        }
        let Some(cmd_id) = entry_command_id(entry) else {
            return;
        };
        let out = MenuCommandOut {
            opener: self.opener,
            command_id: cmd_id,
        };
        self.last_command = Some(out);
        self.close_requested = true;
        self.invoke_command(out, cx);
        cx.request_layout(self);
    }

    fn invoke_command(&mut self, out: MenuCommandOut, cx: &mut EventCx) {
        let Some(mut cb) = self.on_command.take() else {
            return;
        };
        let res = catch_unwind(AssertUnwindSafe(|| cb(self, out, cx)));
        self.on_command = Some(cb);
        if let Err(payload) = res {
            resume_unwind(payload);
        }
    }
}

fn bool_handled(yes: bool) -> Handled {
    if yes {
        Handled::Yes
    } else {
        Handled::No
    }
}
