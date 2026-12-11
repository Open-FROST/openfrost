//! This module handles pointer, keyboard and accessibility activation for [`Button`].

use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};

use super::Button;
use crate::access::NodeIdMap;
use crate::event::{Cursor, Event, Handled, Key, Mods, MouseButton};
use crate::geometry::Point;
use crate::widget::EventCx;

impl Button {
    pub(super) fn handle_event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        if !cx.runs_for(self) {
            return Handled::No;
        }
        if self.pressed && !cx.has_pointer_capture(self, self.id) {
            self.pressed = false;
            cx.request_redraw(self);
        }
        match *ev {
            Event::MouseMove { at, .. } => self.handle_mouse_move(cx, at),
            Event::MouseDown {
                at,
                button: MouseButton::Left,
                ..
            } => self.handle_mouse_down(cx, at),
            Event::MouseUp {
                at,
                button: MouseButton::Left,
                ..
            } => self.handle_mouse_up(cx, at),
            Event::Key {
                key,
                mods,
                down: true,
            } => self.handle_key(cx, key, mods),
            Event::FocusWindow(false) => self.handle_window_blur(cx),
            _ => Handled::No,
        }
    }

    fn handle_window_blur(&mut self, cx: &mut EventCx) -> Handled {
        if self.pressed {
            self.pressed = false;
            cx.request_redraw(self);
        }
        Handled::No
    }

    fn handle_mouse_move(&mut self, cx: &mut EventCx, at: Point) -> Handled {
        if self.disabled {
            if self.local_rect().contains(at) {
                cx.set_cursor(self, Cursor::NotAllowed);
            }
            return Handled::No;
        }
        if cx.has_pointer_capture(self, self.id) {
            let inside = self.local_rect().contains(at);
            if self.pressed != inside {
                self.pressed = inside;
                cx.request_redraw(self);
            }
            cx.set_cursor(self, Cursor::Pointer);
            return Handled::Yes;
        }
        if self.local_rect().contains(at) {
            cx.set_cursor(self, Cursor::Pointer);
        }
        Handled::No
    }

    fn handle_mouse_down(&mut self, cx: &mut EventCx, at: Point) -> Handled {
        if self.disabled || !self.local_rect().contains(at) {
            return Handled::No;
        }
        self.pressed = true;
        cx.request_focus(self, Some(self.id));
        cx.capture_pointer(self, self.id);
        cx.set_cursor(self, Cursor::Pointer);
        cx.request_redraw(self);
        Handled::Yes
    }

    fn handle_mouse_up(&mut self, cx: &mut EventCx, at: Point) -> Handled {
        if !cx.has_pointer_capture(self, self.id) {
            return Handled::No;
        }
        let inside = self.local_rect().contains(at);
        self.pressed = false;
        cx.release_pointer(self);
        cx.request_redraw(self);
        if !self.disabled && inside {
            self.activate(cx);
        }
        Handled::Yes
    }

    fn handle_key(&mut self, cx: &mut EventCx, key: Key, mods: Mods) -> Handled {
        if self.disabled || mods.cmd || mods.ctrl || mods.alt || !cx.is_focused(self, self.id) {
            return Handled::No;
        }
        if matches!(key, Key::Enter | Key::Space) {
            self.activate(cx);
            cx.request_redraw(self);
            return Handled::Yes;
        }
        Handled::No
    }

    fn activate(&mut self, cx: &mut EventCx) {
        let Some(mut cb) = self.on_press.take() else {
            return;
        };
        let result = catch_unwind(AssertUnwindSafe(|| cb(self, cx)));
        self.on_press = Some(cb);
        if let Err(payload) = result {
            resume_unwind(payload);
        }
    }

    pub(super) fn activate_from_a11y(&mut self) {
        let Some(mut cb) = self.on_press.take() else {
            return;
        };
        let theme = self.last_theme;
        let mut temp_ids = NodeIdMap::new();
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            let mut cx = EventCx::for_a11y_action(self, &theme, &mut temp_ids);
            cb(self, &mut cx);
            cx.into_outcome()
        }));
        self.on_press = Some(cb);
        match outcome {
            Ok(out) => {
                self.pending_effects
                    .extend(out.effects.into_iter().map(|t| t.effect));
                self.pending_a11y.extend(out.a11y_events);
                if let Some(req) = out.focus_request {
                    self.pending_focus = Some(req);
                }
            }
            Err(payload) => resume_unwind(payload),
        }
    }
}
