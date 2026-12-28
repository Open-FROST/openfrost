//! This module handles keyboard, pointer and accessibility commands for [`SideRail`].

use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};

use super::SideRail;
use crate::access::{A11yAction, A11yResult, NodeId};
use crate::action_scope::run_with_action_cx;
use crate::event::{Cursor, Event, Handled, Key, Mods, MouseButton};
use crate::event_cx::Entry;
use crate::geometry::{Point, Rect};
use crate::widget::EventCx;

impl SideRail {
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
            } => self.on_key_down(cx, key, mods),
            _ => Handled::No,
        }
    }

    fn on_mouse_move(&self, cx: &mut EventCx, at: Point) -> Handled {
        if let Some(idx) = self.hit_item(at) {
            let cursor = if self.items[idx].enabled {
                Cursor::Pointer
            } else {
                Cursor::NotAllowed
            };
            cx.set_cursor(self, cursor);
        }
        Handled::No
    }

    fn on_left_down(&mut self, cx: &mut EventCx, at: Point) -> Handled {
        let Some(idx) = self.hit_item(at) else {
            return Handled::No;
        };
        if !self.items[idx].enabled {
            return Handled::Yes;
        }
        self.active = idx;
        self.current = idx;
        self.ensure_active_visible();
        cx.request_focus(self, Some(self.id));
        self.invoke_select(idx, cx);
        cx.request_layout(self);
        Handled::Yes
    }

    fn on_scroll(&mut self, cx: &mut EventCx, at: Point, dy: f32) -> Handled {
        let bounds = Rect::from_origin_size(Point::ZERO, self.size);
        if !bounds.contains(at) || !dy.is_finite() {
            return Handled::No;
        }
        let next = (self.scroll_y + dy).clamp(0.0, self.max_scroll());
        if next.to_bits() == self.scroll_y.to_bits() {
            return Handled::No;
        }
        self.scroll_y = next;
        cx.request_redraw(self);
        Handled::Yes
    }

    fn on_key_down(&mut self, cx: &mut EventCx, key: Key, mods: Mods) -> Handled {
        if !cx.is_focused(self, self.id) || mods.any() || !self.has_enabled() {
            return Handled::No;
        }
        match key {
            Key::Up => self.step_active(cx, false),
            Key::Down => self.step_active(cx, true),
            Key::Home => self.jump_active(cx, false),
            Key::End => self.jump_active(cx, true),
            Key::Enter | Key::Space => self.activate_current(cx),
            _ => Handled::No,
        }
    }

    fn step_active(&mut self, cx: &mut EventCx, forward: bool) -> Handled {
        let next = if forward {
            ((self.active + 1)..self.items.len()).find(|&i| self.items[i].enabled)
        } else {
            (0..self.active).rev().find(|&i| self.items[i].enabled)
        };
        let before_scroll = self.scroll_y;
        if let Some(idx) = next {
            self.active = idx;
        }
        self.ensure_active_visible();
        if next.is_some() || self.scroll_y.to_bits() != before_scroll.to_bits() {
            cx.request_redraw(self);
        }
        Handled::Yes
    }

    fn jump_active(&mut self, cx: &mut EventCx, to_end: bool) -> Handled {
        let next = if to_end {
            self.items.iter().rposition(|item| item.enabled)
        } else {
            self.items.iter().position(|item| item.enabled)
        };
        let before_scroll = self.scroll_y;
        if let Some(idx) = next {
            self.active = idx;
        }
        self.ensure_active_visible();
        if next.is_some() || self.scroll_y.to_bits() != before_scroll.to_bits() {
            cx.request_redraw(self);
        }
        Handled::Yes
    }

    fn activate_current(&mut self, cx: &mut EventCx) -> Handled {
        let Some(item) = self.items.get(self.active) else {
            return Handled::No;
        };
        if !item.enabled {
            return Handled::No;
        }
        let idx = self.active;
        self.current = idx;
        self.ensure_active_visible();
        self.invoke_select(idx, cx);
        cx.request_layout(self);
        Handled::Yes
    }

    fn hit_item(&self, at: Point) -> Option<usize> {
        let bounds = Rect::from_origin_size(Point::ZERO, self.size);
        if !bounds.contains(at) {
            return None;
        }
        (0..self.items.len()).find(|&idx| self.item_rect(idx).contains(at))
    }

    fn invoke_select(&mut self, idx: usize, cx: &mut EventCx) {
        let Some(mut cb) = self.on_select.take() else {
            return;
        };
        let result = catch_unwind(AssertUnwindSafe(|| cb(self, idx, cx)));
        self.on_select = Some(cb);
        if let Err(payload) = result {
            resume_unwind(payload);
        }
    }

    pub(super) fn perform_rail_a11y(&mut self, id: NodeId, action: A11yAction) -> A11yResult {
        if id == self.id {
            return match action {
                A11yAction::Focus if self.has_enabled() => A11yResult::Handled,
                A11yAction::Focus => A11yResult::Rejected,
                _ => A11yResult::Unsupported,
            };
        }
        let Some(idx) = self.a11y_items.borrow().get(&id).copied() else {
            return A11yResult::Unsupported;
        };
        if self.items.get(idx).is_none_or(|item| !item.enabled) {
            return A11yResult::Rejected;
        }
        match action {
            A11yAction::Focus => {
                self.active = idx;
                self.ensure_active_visible();
                A11yResult::Handled
            }
            A11yAction::Press => {
                self.active = idx;
                self.current = idx;
                self.ensure_active_visible();
                self.activate_from_a11y(idx);
                A11yResult::Handled
            }
            _ => A11yResult::Unsupported,
        }
    }

    fn activate_from_a11y(&mut self, idx: usize) {
        let Some(mut cb) = self.on_select.take() else {
            return;
        };
        let entry = Entry::of(0, self);
        let theme = self.last_theme;
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            run_with_action_cx(entry, theme, |cx| cb(self, idx, cx))
        }));
        self.on_select = Some(cb);
        match outcome {
            Ok(out) => {
                self.pending_effects
                    .extend(out.effects.into_iter().map(|t| t.effect));
                self.pending_a11y.extend(out.a11y_events);
                if let Some(req) = out.callbacks.last().map(|r| r.0) {
                    self.pending_focus = Some(req);
                }
            }
            Err(payload) => resume_unwind(payload),
        }
    }
}
