//! This module handles keyboard and pointer events for [`SecureTextField`] while wiping incoming
//! text buffers and refusing copy, cut, undo, drag and IME composition.

use super::SecureTextField;
use crate::access::A11yEvent;
use crate::event::{Cursor, Event, Handled, Key, Mods, MouseButton};
use crate::geometry::Point;
use crate::theme::TextStyle;
use crate::widget::EventCx;

impl SecureTextField {
    pub(super) fn handle_event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        if !cx.runs_for(self) {
            return Handled::No;
        }
        if is_text_event(ev) {
            cx.wipe_event(self);
        }
        match ev {
            Event::MouseMove { at, .. } => self.on_mouse_move(cx, *at),
            Event::MouseDown {
                at,
                button: MouseButton::Left,
                mods,
                ..
            } => self.on_mouse_down(cx, *at, *mods),
            Event::Key {
                key,
                mods,
                down: true,
            } => self.on_key_down(cx, *key, *mods),
            Event::Text(text) => self.on_text(cx, text),
            Event::Paste(text) => self.on_paste(cx, text),
            Event::ImePreedit { .. }
            | Event::ImeCommit(_)
            | Event::ImeUnmark
            | Event::ImePreeditRange { .. }
            | Event::ImeReplace { .. } => Handled::Yes,
            _ => Handled::No,
        }
    }

    fn on_mouse_move(&mut self, cx: &mut EventCx, at: Point) -> Handled {
        if !self.local_rect().contains(at) {
            return Handled::No;
        }
        let cursor = if self.disabled {
            Cursor::NotAllowed
        } else {
            Cursor::Text
        };
        cx.set_cursor(self, cursor);
        Handled::No
    }

    fn on_mouse_down(&mut self, cx: &mut EventCx, at: Point, mods: Mods) -> Handled {
        if self.disabled || !self.local_rect().contains(at) {
            return Handled::No;
        }
        cx.request_focus(self, Some(self.id));
        cx.set_cursor(self, Cursor::Text);
        // No drag capture and no word double-click selection, avoiding secret boundary leaks.
        let pt = cx.theme().font_size(TextStyle::Body);
        let font = cx.fonts().for_style(TextStyle::Body);
        let pos = self.hit_offset(font, pt, at.x);
        self.update_caret(cx, pos, mods.shift);
        Handled::Yes
    }

    fn on_key_down(&mut self, cx: &mut EventCx, key: Key, mods: Mods) -> Handled {
        if self.disabled || !cx.is_focused(self, self.id) {
            return Handled::No;
        }
        let primary = (mods.cmd || mods.ctrl) && !mods.alt;
        match key {
            Key::Char('a') if primary && !mods.shift => self.select_all(cx),
            Key::Char('c' | 'x' | 'z') if primary => Handled::Yes,
            Key::Char(_) | Key::Space => Handled::No,
            Key::Left => self.move_left(cx, mods),
            Key::Right => self.move_right(cx, mods),
            Key::Home => self.update_caret(cx, 0, mods.shift),
            Key::End => self.update_caret(cx, self.buf.char_count(), mods.shift),
            Key::Backspace => self.on_backspace(cx),
            Key::Delete => self.on_delete(cx),
            _ => Handled::No,
        }
    }

    fn select_all(&mut self, cx: &mut EventCx) -> Handled {
        let prev = (self.buf.caret, self.buf.selection());
        self.buf.set_selection(0, self.buf.char_count());
        self.finish_nav(cx, prev);
        Handled::Yes
    }

    fn move_left(&mut self, cx: &mut EventCx, mods: Mods) -> Handled {
        let next = if mods.cmd {
            0
        } else {
            let (start, end) = self.buf.selection();
            if !mods.shift && start < end {
                start
            } else {
                self.buf.caret.saturating_sub(1)
            }
        };
        self.update_caret(cx, next, mods.shift)
    }

    fn move_right(&mut self, cx: &mut EventCx, mods: Mods) -> Handled {
        let count = self.buf.char_count();
        let next = if mods.cmd {
            count
        } else {
            let (start, end) = self.buf.selection();
            if !mods.shift && start < end {
                end
            } else {
                (self.buf.caret + 1).min(count)
            }
        };
        self.update_caret(cx, next, mods.shift)
    }

    fn update_caret(&mut self, cx: &mut EventCx, pos: usize, extend: bool) -> Handled {
        let prev = (self.buf.caret, self.buf.selection());
        self.buf.set_caret(pos, extend);
        self.finish_nav(cx, prev);
        Handled::Yes
    }

    fn on_backspace(&mut self, cx: &mut EventCx) -> Handled {
        if self.read_only {
            return Handled::Yes;
        }
        let prev = (self.buf.caret, self.buf.selection());
        let _ = self.buf.delete_backward();
        self.finish_nav(cx, prev);
        Handled::Yes
    }

    fn on_delete(&mut self, cx: &mut EventCx) -> Handled {
        if self.read_only {
            return Handled::Yes;
        }
        let prev = (self.buf.caret, self.buf.selection());
        let _ = self.buf.delete_forward();
        self.finish_nav(cx, prev);
        Handled::Yes
    }

    fn on_text(&mut self, cx: &mut EventCx, text: &str) -> Handled {
        if self.disabled || self.read_only || !cx.is_focused(self, self.id) {
            return Handled::Yes;
        }
        let prev = (self.buf.caret, self.buf.selection());
        let _ = self.buf.insert_at_selection(text);
        self.finish_nav(cx, prev);
        Handled::Yes
    }

    fn on_paste(&mut self, cx: &mut EventCx, text: &str) -> Handled {
        if !self.allow_paste || self.disabled || self.read_only || !cx.is_focused(self, self.id) {
            return Handled::Yes;
        }
        let prev = (self.buf.caret, self.buf.selection());
        let _ = self.buf.insert_at_selection(text);
        self.finish_nav(cx, prev);
        Handled::Yes
    }

    fn finish_nav(&mut self, cx: &mut EventCx, prev: (usize, (usize, usize))) {
        let pt = cx.theme().font_size(TextStyle::Body);
        let font = cx.fonts().for_style(TextStyle::Body);
        self.sync_scroll(font, pt);
        cx.request_redraw(self);
        if self.buf.caret != prev.0 {
            cx.emit_a11y(
                self,
                A11yEvent::CaretChanged {
                    id: self.id,
                    caret: self.buf.caret,
                },
            );
        }
        let sel = self.buf.selection();
        if sel != prev.1 {
            cx.emit_a11y(
                self,
                A11yEvent::SelectionTextChanged {
                    id: self.id,
                    selection: sel,
                },
            );
        }
    }
}

fn is_text_event(ev: &Event) -> bool {
    matches!(
        ev,
        Event::Text(_)
            | Event::Paste(_)
            | Event::ImeCommit(_)
            | Event::ImeUnmark
            | Event::ImePreedit { .. }
            | Event::ImePreeditRange { .. }
            | Event::ImeReplace { .. }
    )
}
