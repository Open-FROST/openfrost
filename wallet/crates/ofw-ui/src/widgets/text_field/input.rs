//! This module handles keyboard and IME input for [`TextField`].

use super::TextField;
use crate::event::{Event, Handled, Key, Mods, MouseButton};
use crate::widget::EventCx;

impl TextField {
    pub(super) fn handle_event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        if !cx.runs_for(self) {
            return Handled::No;
        }
        if self.dragging && !cx.has_pointer_capture(self, self.id) {
            self.dragging = false;
        }
        self.dispatch_event(cx, ev)
    }

    fn dispatch_event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        match ev {
            Event::MouseMove { at, .. } => self.on_mouse_move(cx, *at),
            Event::MouseDown {
                at,
                button: MouseButton::Left,
                mods,
                clicks,
            } => self.on_mouse_down(cx, *at, *mods, *clicks),
            Event::MouseUp {
                button: MouseButton::Left,
                ..
            } => self.on_mouse_up(cx),
            Event::Key {
                key,
                mods,
                down: true,
            } => self.on_key_down(cx, *key, *mods),
            Event::Text(text) | Event::Paste(text) => self.on_text_input(cx, text),
            Event::FocusWindow(false) => self.on_window_blur(cx),
            _ => self.dispatch_ime(cx, ev),
        }
    }

    fn dispatch_ime(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        match ev {
            Event::ImePreedit { text, caret } => {
                self.on_ime_preedit(cx, None, text, (*caret, *caret))
            }
            Event::ImePreeditRange {
                range,
                text,
                selection,
            } => self.on_ime_preedit(cx, *range, text, *selection),
            Event::ImeUnmark => self.on_unmark(cx),
            Event::ImeCommit(text) => self.on_ime_replace(cx, self.buf.composition_range(), text),
            Event::ImeReplace { range, text } => self.on_ime_replace(cx, *range, text),
            _ => Handled::No,
        }
    }

    fn on_key_down(&mut self, cx: &mut EventCx, key: Key, mods: Mods) -> Handled {
        if self.disabled || !cx.is_focused(self, self.id) {
            return Handled::No;
        }
        let primary = (mods.cmd || mods.ctrl) && !mods.alt;
        match key {
            Key::Char('a') if primary && !mods.shift => self.select_all(cx),
            Key::Char('c') if primary && !mods.shift => self.copy_selection(cx),
            Key::Char('x') if primary && !mods.shift => self.cut_selection(cx),
            Key::Char(_) | Key::Space => Handled::No,
            Key::Left => self.move_left(cx, mods),
            Key::Right => self.move_right(cx, mods),
            Key::Home => self.move_to(cx, 0, mods.shift),
            Key::End => self.move_to(cx, self.buf.scalar_len(), mods.shift),
            Key::Backspace | Key::Delete => self.on_delete(cx, key),
            Key::Tab if !mods.cmd && !mods.ctrl && !mods.alt => self.cancel_preedit(cx),
            _ => Handled::No,
        }
    }

    fn cancel_preedit(&mut self, cx: &mut EventCx) -> Handled {
        if self.buf.preedit.take().is_some() {
            if self.bump_edit() {
                cx.request_layout(self);
            }
            self.refresh_scroll(cx);
            cx.request_redraw(self);
        }
        Handled::No
    }

    fn select_all(&mut self, cx: &mut EventCx) -> Handled {
        self.buf.set_selection(0, self.buf.scalar_len());
        self.refresh_scroll(cx);
        cx.request_redraw(self);
        Handled::Yes
    }

    fn copy_selection(&mut self, cx: &mut EventCx) -> Handled {
        if self.buf.preedit.is_some() {
            return Handled::Yes;
        }
        let selected = self.buf.selected_raw();
        if !selected.is_empty() {
            cx.set_clipboard(self, selected.to_string());
        }
        Handled::Yes
    }

    fn cut_selection(&mut self, cx: &mut EventCx) -> Handled {
        if self.read_only || self.buf.preedit.is_some() {
            return Handled::Yes;
        }
        let range = self.buf.committed_selection();
        if range.0 != range.1 && self.accept_event(cx, range, "", false) {
            cx.set_clipboard(self, self.buf.selected_raw().to_owned());
            let changed = self.buf.replace_range(range, "");
            self.finish_edit(cx, changed);
        }
        Handled::Yes
    }

    fn move_left(&mut self, cx: &mut EventCx, mods: Mods) -> Handled {
        let next = if mods.cmd {
            0
        } else if mods.alt {
            self.buf.prev_word()
        } else {
            let (start, end) = self.buf.committed_selection();
            if !mods.shift && start < end {
                start
            } else {
                self.buf.caret.saturating_sub(1)
            }
        };
        self.move_to(cx, next, mods.shift)
    }

    fn move_right(&mut self, cx: &mut EventCx, mods: Mods) -> Handled {
        let len = self.buf.scalar_len();
        let next = if mods.cmd {
            len
        } else if mods.alt {
            self.buf.next_word()
        } else {
            let (start, end) = self.buf.committed_selection();
            if !mods.shift && start < end {
                end
            } else {
                (self.buf.caret + 1).min(len)
            }
        };
        self.move_to(cx, next, mods.shift)
    }

    fn move_to(&mut self, cx: &mut EventCx, pos: usize, extend: bool) -> Handled {
        self.buf.set_caret(pos, extend);
        self.refresh_scroll(cx);
        cx.request_redraw(self);
        Handled::Yes
    }

    fn finish_edit(&mut self, cx: &mut EventCx, changed: bool) {
        if changed && self.notify_change() {
            cx.request_layout(self);
        }
        self.refresh_scroll(cx);
        cx.request_redraw(self);
    }

    fn on_delete(&mut self, cx: &mut EventCx, key: Key) -> Handled {
        if self.read_only {
            return Handled::Yes;
        }
        let (start, end) = self.buf.committed_selection();
        let range = if start != end {
            (start, end)
        } else if key == Key::Backspace {
            (start.saturating_sub(1), end)
        } else {
            (start, end + 1)
        };
        self.replace_committed(cx, range, "")
    }

    fn replace_committed(
        &mut self,
        cx: &mut EventCx,
        range: (usize, usize),
        text: &str,
    ) -> Handled {
        if self.accept_event(cx, range, text, false) {
            self.buf.preedit = None;
            let changed = self.buf.replace_range(range, text);
            self.finish_edit(cx, changed);
        }
        Handled::Yes
    }

    fn on_text_input(&mut self, cx: &mut EventCx, text: &str) -> Handled {
        if self.disabled || self.read_only || !cx.is_focused(self, self.id) {
            return Handled::No;
        }
        self.replace_committed(cx, self.buf.committed_selection(), text)
    }

    fn on_ime_preedit(
        &mut self,
        cx: &mut EventCx,
        range: Option<(usize, usize)>,
        text: &str,
        selection: (usize, usize),
    ) -> Handled {
        // An empty preedit cancels active composition even when disabled or read-only.
        if text.is_empty() {
            if !self.has_preedit() {
                return Handled::No;
            }
            self.cancel_preedit(cx);
            return Handled::Yes;
        }
        if self.disabled || self.read_only || !cx.is_focused(self, self.id) {
            return Handled::No;
        }
        let range = range.unwrap_or_else(|| self.buf.composition_range());
        if !self.accept_event(cx, range, text, true) {
            return Handled::Yes;
        }
        self.committed_preedit = false;
        self.buf.update_preedit(range, text, selection);
        self.refresh_scroll(cx);
        cx.request_redraw(self);
        Handled::Yes
    }

    /// Whether the last marked edit ended with an explicit IME commit, even if its text was unchanged.
    pub fn committed_preedit(&self) -> bool {
        self.committed_preedit
    }

    fn on_unmark(&mut self, cx: &mut EventCx) -> Handled {
        if !self.has_preedit() || self.disabled || self.read_only || !cx.is_focused(self, self.id) {
            return Handled::No;
        }
        // An empty splice checks the entire composed document without moving its selection.
        if self.accept_event(cx, (0, 0), "", true) {
            self.committed_preedit = true;
            cx.request_layout(self);
            let changed = self.buf.materialize_preedit();
            self.finish_edit(cx, changed);
        }
        Handled::Yes
    }

    fn on_ime_replace(&mut self, cx: &mut EventCx, range: (usize, usize), text: &str) -> Handled {
        if self.disabled || self.read_only || !cx.is_focused(self, self.id) {
            return Handled::No;
        }
        if !self.accept_event(cx, range, text, true) {
            return Handled::Yes;
        }
        self.committed_preedit = self.has_preedit();
        if self.committed_preedit {
            cx.request_layout(self);
        }
        let changed = self.buf.replace_range(range, text);
        self.finish_edit(cx, changed);
        Handled::Yes
    }
}
