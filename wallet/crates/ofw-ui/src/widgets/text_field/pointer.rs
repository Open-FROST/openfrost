//! This module handles pointer clicks, drag selection and blur events for [`TextField`].

use super::TextField;
use crate::event::{Cursor, Handled, Mods};
use crate::geometry::Point;
use crate::theme::TextStyle;
use crate::widget::EventCx;

impl TextField {
    pub(super) fn on_window_blur(&mut self, cx: &mut EventCx) -> Handled {
        self.dragging = false;
        if self.buf.preedit.take().is_some() {
            if self.bump_edit() {
                cx.request_layout(self);
            }
            self.refresh_scroll(cx);
            cx.request_redraw(self);
        }
        Handled::No
    }

    pub(super) fn on_mouse_move(&mut self, cx: &mut EventCx, at: Point) -> Handled {
        if self.disabled {
            if self.local_rect().contains(at) {
                cx.set_cursor(self, Cursor::NotAllowed);
            }
            return Handled::No;
        }
        if self.dragging && cx.has_pointer_capture(self, self.id) {
            let pos = self.hit_offset_for_cx(cx, at.x);
            self.buf.set_caret(pos, true);
            self.refresh_scroll(cx);
            cx.set_cursor(self, Cursor::Text);
            cx.request_redraw(self);
            return Handled::Yes;
        }
        if self.local_rect().contains(at) {
            cx.set_cursor(self, Cursor::Text);
        }
        Handled::No
    }

    pub(super) fn on_mouse_down(
        &mut self,
        cx: &mut EventCx,
        at: Point,
        mods: Mods,
        clicks: u8,
    ) -> Handled {
        if self.disabled || !self.local_rect().contains(at) {
            return Handled::No;
        }
        cx.request_focus(self, Some(self.id));
        cx.set_cursor(self, Cursor::Text);
        let pos = self.hit_offset_for_cx(cx, at.x);
        if !self.read_only && self.buf.materialize_preedit() && self.notify_change() {
            cx.request_layout(self);
        }
        self.apply_click_selection(cx, pos, mods.shift, clicks);
        self.refresh_scroll(cx);
        cx.request_redraw(self);
        Handled::Yes
    }

    fn apply_click_selection(&mut self, cx: &mut EventCx, pos: usize, shift: bool, clicks: u8) {
        if clicks >= 3 {
            self.buf.set_selection(0, self.buf.scalar_len());
            self.dragging = false;
        } else if clicks == 2 {
            let (start, end) = self.buf.word_range_at(pos);
            self.buf.set_selection(start, end);
            self.dragging = false;
        } else {
            self.buf.set_caret(pos, shift);
            self.dragging = true;
            cx.capture_pointer(self, self.id);
        }
    }

    pub(super) fn on_mouse_up(&mut self, cx: &mut EventCx) -> Handled {
        if !self.dragging && !cx.has_pointer_capture(self, self.id) {
            return Handled::No;
        }
        self.dragging = false;
        cx.release_pointer(self);
        Handled::Yes
    }

    fn hit_offset_for_cx(&self, cx: &EventCx, local_x: f32) -> usize {
        let pt = cx.theme().font_size(TextStyle::Body);
        let font = cx.fonts().for_style(TextStyle::Body);
        self.hit_offset(font, pt, local_x)
    }

    pub(super) fn refresh_scroll(&mut self, cx: &EventCx) {
        let pt = cx.theme().font_size(TextStyle::Body);
        let font = cx.fonts().for_style(TextStyle::Body);
        self.sync_scroll(font, pt);
    }
}
