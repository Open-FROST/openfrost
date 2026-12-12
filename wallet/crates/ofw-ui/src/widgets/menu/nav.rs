//! This module handles keyboard and pointer navigation for [`super::Menu`].

use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};

use super::actions::{
    entry_at, entry_command_id, first_selectable, is_selectable, MAX_SUBMENU_DEPTH,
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
            Event::Key {
                key,
                mods,
                down: true,
            } => self.on_key_down(cx, key, mods),
            _ => Handled::No,
        }
    }

    fn on_mouse_move(&mut self, cx: &mut EventCx, at: Point) -> Handled {
        let Some(path) = self.hit_path(at) else {
            return Handled::No;
        };
        let Some(entry) = entry_at(&self.spec, &path) else {
            return Handled::No;
        };
        if is_selectable(entry) {
            cx.set_cursor(self, Cursor::Pointer);
            if self.active_path != path {
                self.active_path = path;
                cx.request_layout(self);
            }
        } else if !matches!(entry, MenuEntry::Separator) {
            cx.set_cursor(self, Cursor::NotAllowed);
        }
        Handled::No
    }

    fn on_left_down(&mut self, cx: &mut EventCx, at: Point) -> Handled {
        let Some(path) = self.hit_path(at) else {
            return Handled::No;
        };
        let Some(entry) = entry_at(&self.spec, &path).cloned() else {
            return Handled::No;
        };
        if !is_selectable(&entry) {
            return Handled::Yes;
        }
        self.active_path = path;
        cx.request_focus(self, Some(self.id));
        self.activate_entry(cx, &entry);
        Handled::Yes
    }

    fn on_key_down(&mut self, cx: &mut EventCx, key: Key, mods: Mods) -> Handled {
        if key == Key::Escape {
            if self.active_path.len() > 1 {
                let _ = self.active_path.pop();
                cx.request_layout(self);
                return Handled::Yes;
            }
            return Handled::No;
        }
        if !cx.is_focused(self, self.id) || mods.any() {
            return Handled::No;
        }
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
        let Some((items, cur)) = self.current_level() else {
            return Handled::No;
        };
        let next = if forward {
            ((cur + 1)..items.len()).find(|&i| is_selectable(&items[i]))
        } else {
            (0..cur).rev().find(|&i| is_selectable(&items[i]))
        };
        if let Some(idx) = next {
            if let Some(last) = self.active_path.last_mut() {
                *last = idx;
            }
            cx.request_layout(self);
        }
        Handled::Yes
    }

    fn jump_active(&mut self, cx: &mut EventCx, to_end: bool) -> Handled {
        let Some((items, _)) = self.current_level() else {
            return Handled::No;
        };
        let next = if to_end {
            items.iter().rposition(is_selectable)
        } else {
            items.iter().position(is_selectable)
        };
        if let Some(idx) = next {
            if let Some(last) = self.active_path.last_mut() {
                *last = idx;
            }
            cx.request_layout(self);
        }
        Handled::Yes
    }

    fn expand_active(&mut self, cx: &mut EventCx) -> Handled {
        if self.active_path.len() >= MAX_SUBMENU_DEPTH {
            return Handled::Yes;
        }
        let Some(MenuEntry::Submenu { spec, .. }) = entry_at(&self.spec, &self.active_path) else {
            return Handled::Yes;
        };
        if let Some(first) = first_selectable(spec) {
            self.active_path.push(first);
            cx.request_layout(self);
        }
        Handled::Yes
    }

    fn collapse_active(&mut self, cx: &mut EventCx) -> Handled {
        if self.active_path.len() > 1 {
            let _ = self.active_path.pop();
            cx.request_layout(self);
        }
        Handled::Yes
    }

    fn activate_active(&mut self, cx: &mut EventCx) -> Handled {
        let Some(entry) = entry_at(&self.spec, &self.active_path).cloned() else {
            return Handled::No;
        };
        if !is_selectable(&entry) {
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
