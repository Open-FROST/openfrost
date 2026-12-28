//! This module manages raw UTF-8 text storage, scalar selections, IME preedit and word jumps for
//! [`super::TextField`].

use super::screen::Input;
use ofw_font::display_safe;

/// Default maximum character count for unbounded text fields.
const DEFAULT_MAX_CHARS: usize = 4_096;
/// Hard ceiling for explicit `TextField::max_chars` limits.
pub(super) const HARD_MAX_CHARS: usize = 65_536;

/// The entire provisional document stays separate from the committed text.
/// Each native range can cover any part of the preceding document.
pub(super) struct Preedit {
    marked: (usize, usize),
    document: Input,
    selection: (usize, usize),
}

/// `TextBuffer` stores raw UTF-8 text and selection offsets in Unicode scalar values.
pub(super) struct TextBuffer {
    pub(super) committed: String,
    pub(super) anchor: usize,
    pub(super) caret: usize,
    pub(super) preedit: Option<Preedit>,
    pub(super) max_chars: usize,
}

impl Drop for TextBuffer {
    fn drop(&mut self) {
        crate::wipe_string(&mut self.committed);
    }
}

impl TextBuffer {
    pub(super) fn new() -> TextBuffer {
        TextBuffer {
            committed: String::new(),
            anchor: 0,
            caret: 0,
            preedit: None,
            max_chars: DEFAULT_MAX_CHARS,
        }
    }

    pub(super) fn scalar_len(&self) -> usize {
        self.committed.chars().count()
    }

    pub(super) fn composed_scalar_len(&self) -> usize {
        self.composed_raw().chars().count()
    }

    pub(super) fn committed_selection(&self) -> (usize, usize) {
        if self.anchor <= self.caret {
            (self.anchor, self.caret)
        } else {
            (self.caret, self.anchor)
        }
    }

    pub(super) fn truncate(&mut self, end: usize) {
        let kept = self.committed[..end].to_owned();
        crate::wipe_string(&mut self.committed);
        self.committed = kept;
        let len = self.scalar_len();
        self.anchor = self.anchor.min(len);
        self.caret = self.caret.min(len);
    }

    pub(super) fn set_text(&mut self, text: &str) {
        self.preedit = None;
        crate::wipe_string(&mut self.committed);
        self.committed = take_chars(text, self.max_chars);
        let end = self.scalar_len();
        self.anchor = end;
        self.caret = end;
    }

    pub(super) fn replace_range(&mut self, range: (usize, usize), insert: &str) -> bool {
        let raw = self.composed_raw();
        let len = raw.chars().count();
        let start = range.0.min(len);
        let end = range.1.clamp(start, len);
        let room = self.max_chars.saturating_sub(len - (end - start));
        let piece = &insert[..scalar_to_byte(insert, room)];
        let left = &raw[..scalar_to_byte(raw, start)];
        let right = &raw[scalar_to_byte(raw, end)..];
        // Build the final value once. Growing either old buffer in place could
        // release its contents before we have a chance to wipe them.
        let next = [left, piece, right].concat();
        let changed = self.committed != next;
        self.preedit = None;
        crate::wipe_string(&mut self.committed);
        self.committed = next;
        self.anchor = start + piece.chars().count();
        self.caret = self.anchor;
        changed
    }

    pub(super) fn composition_range(&self) -> (usize, usize) {
        self.preedit
            .as_ref()
            .map_or_else(|| self.committed_selection(), |p| p.marked)
    }

    pub(super) fn selected_raw(&self) -> &str {
        let (start, end) = self.committed_selection();
        let start_b = scalar_to_byte(&self.committed, start);
        let end_b = scalar_to_byte(&self.committed, end);
        &self.committed[start_b..end_b]
    }

    pub(super) fn set_caret(&mut self, pos: usize, extend: bool) {
        self.preedit = None;
        let clamped = pos.min(self.scalar_len());
        self.caret = clamped;
        if !extend {
            self.anchor = clamped;
        }
    }

    pub(super) fn set_selection(&mut self, start: usize, end: usize) {
        self.preedit = None;
        let len = self.scalar_len();
        self.anchor = start.min(len);
        self.caret = end.min(len);
    }

    pub(super) fn update_preedit(
        &mut self,
        range: (usize, usize),
        text: &str,
        selection: (usize, usize),
    ) {
        let raw = self.composed_raw();
        let len = self.composed_scalar_len();
        let start = range.0.min(len);
        let end = range.1.clamp(start, len);
        let room = self.max_chars.saturating_sub(len - (end - start));
        let piece = &text[..scalar_to_byte(text, room)];
        if piece.is_empty() {
            self.preedit = None;
            return;
        }
        let count = piece.chars().count();
        let left = &raw[..scalar_to_byte(raw, start)];
        let right = &raw[scalar_to_byte(raw, end)..];
        self.preedit = Some(Preedit {
            marked: (start, start + count),
            document: Input([left, piece, right].concat()),
            selection: (
                start + selection.0.min(count),
                start + selection.1.clamp(selection.0.min(count), count),
            ),
        });
    }

    pub(super) fn materialize_preedit(&mut self) -> bool {
        let Some(mut p) = self.preedit.take() else {
            return false;
        };
        let changed = self.committed != p.document.0;
        std::mem::swap(&mut self.committed, &mut p.document.0);
        (self.anchor, self.caret) = p.selection;
        changed
    }

    pub(super) fn composed_raw(&self) -> &str {
        self.preedit
            .as_ref()
            .map_or(&self.committed, |p| &p.document.0)
    }

    pub(super) fn safe_display(&self) -> String {
        // Every scalar keeps one cell in the published geometry.
        display_safe(self.composed_raw(), usize::MAX)
    }

    pub(super) fn marked_range(&self) -> Option<(usize, usize)> {
        self.preedit.as_ref().map(|p| p.marked)
    }

    pub(super) fn active_caret(&self) -> usize {
        self.preedit.as_ref().map_or(self.caret, |p| p.selection.1)
    }

    pub(super) fn active_selection(&self) -> (usize, usize) {
        self.preedit
            .as_ref()
            .map_or_else(|| self.committed_selection(), |p| p.selection)
    }

    pub(super) fn prev_word(&self) -> usize {
        super::words::prev_word(&self.committed, self.caret)
    }

    pub(super) fn next_word(&self) -> usize {
        super::words::next_word(&self.committed, self.caret)
    }

    pub(super) fn word_range_at(&self, pos: usize) -> (usize, usize) {
        super::words::word_range_at(&self.committed, pos)
    }
}

fn take_chars(text: &str, max: usize) -> String {
    text[..scalar_to_byte(text, max)].to_owned()
}

pub(super) fn scalar_to_byte(text: &str, scalar_index: usize) -> usize {
    text.char_indices()
        .nth(scalar_index)
        .map_or(text.len(), |(b, _)| b)
}
