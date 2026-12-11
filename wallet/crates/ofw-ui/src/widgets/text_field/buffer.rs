//! This module manages raw UTF-8 text storage, scalar selections, IME preedit and word jumps for
//! [`super::TextField`].

use ofw_font::display_safe;

/// Default maximum character count for unbounded text fields.
const DEFAULT_MAX_CHARS: usize = 4_096;
/// Hard ceiling for explicit `TextField::max_chars` limits.
const HARD_MAX_CHARS: usize = 65_536;

/// `Preedit` holds active provisional IME text replacing a scalar range in committed text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Preedit {
    pub(super) replace: (usize, usize),
    pub(super) text: String,
    pub(super) caret: usize,
}

/// `TextBuffer` stores raw UTF-8 text and selection offsets in Unicode scalar values.
pub(super) struct TextBuffer {
    pub(super) committed: String,
    pub(super) anchor: usize,
    pub(super) caret: usize,
    pub(super) preedit: Option<Preedit>,
    pub(super) max_chars: usize,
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
        match &self.preedit {
            Some(p) => {
                let removed = p.replace.1.saturating_sub(p.replace.0);
                self.scalar_len()
                    .saturating_sub(removed)
                    .saturating_add(p.text.chars().count())
            }
            None => self.scalar_len(),
        }
    }

    pub(super) fn committed_selection(&self) -> (usize, usize) {
        if self.anchor <= self.caret {
            (self.anchor, self.caret)
        } else {
            (self.caret, self.anchor)
        }
    }

    pub(super) fn set_max_chars(&mut self, max: usize) {
        let cap = max.min(HARD_MAX_CHARS);
        self.max_chars = cap;
        self.preedit = None;
        let truncated = take_chars(&self.committed, cap);
        if truncated.len() != self.committed.len() {
            self.committed = truncated;
        }
        let len = self.scalar_len();
        self.anchor = self.anchor.min(len);
        self.caret = self.caret.min(len);
    }

    pub(super) fn set_text(&mut self, text: &str) {
        self.preedit = None;
        self.committed = take_chars(text, self.max_chars);
        let end = self.scalar_len();
        self.anchor = end;
        self.caret = end;
    }

    pub(super) fn replace_range(&mut self, range: (usize, usize), insert: &str) -> bool {
        let len = self.scalar_len();
        let start = range.0.min(len);
        let end = range.1.min(len).max(start);
        let base_len = len - (end - start);
        let piece = take_chars(insert, self.max_chars.saturating_sub(base_len));
        let start_b = scalar_to_byte(&self.committed, start);
        let end_b = scalar_to_byte(&self.committed, end);
        let piece_chars = piece.chars().count();
        let changed = self.committed[start_b..end_b] != piece;
        self.committed.replace_range(start_b..end_b, &piece);
        self.anchor = start + piece_chars;
        self.caret = self.anchor;
        changed
    }

    pub(super) fn insert_at_selection(&mut self, text: &str) -> bool {
        self.preedit = None;
        let sel = self.committed_selection();
        self.replace_range(sel, text)
    }

    pub(super) fn delete_backward(&mut self) -> bool {
        self.preedit = None;
        let (start, end) = self.committed_selection();
        if start < end {
            return self.replace_range((start, end), "");
        }
        if start == 0 {
            return false;
        }
        self.replace_range((start - 1, start), "")
    }

    pub(super) fn delete_forward(&mut self) -> bool {
        self.preedit = None;
        let (start, end) = self.committed_selection();
        if start < end {
            return self.replace_range((start, end), "");
        }
        if end >= self.scalar_len() {
            return false;
        }
        self.replace_range((end, end + 1), "")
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

    pub(super) fn update_preedit(&mut self, text: &str, caret: usize) {
        if text.is_empty() {
            self.preedit = None;
            return;
        }
        let replace = self
            .preedit
            .as_ref()
            .map_or_else(|| self.committed_selection(), |p| p.replace);
        let len = self.scalar_len();
        let replace = (
            replace.0.min(len),
            replace.1.min(len).max(replace.0.min(len)),
        );
        let base_len = len - (replace.1 - replace.0);
        let piece = take_chars(text, self.max_chars.saturating_sub(base_len));
        if piece.is_empty() {
            self.preedit = None;
            return;
        }
        let clamped_caret = caret.min(piece.chars().count());
        self.preedit = Some(Preedit {
            replace,
            text: piece,
            caret: clamped_caret,
        });
    }

    pub(super) fn materialize_preedit(&mut self) -> bool {
        let Some(p) = self.preedit.take() else {
            return false;
        };
        let changed = self.replace_range(p.replace, &p.text);
        let caret = (p.replace.0 + p.caret).min(self.scalar_len());
        self.anchor = caret;
        self.caret = caret;
        changed
    }

    pub(super) fn commit_preedit(&mut self, text: &str) -> bool {
        let range = match self.preedit.take() {
            Some(p) => p.replace,
            None => self.committed_selection(),
        };
        self.replace_range(range, text)
    }

    pub(super) fn composed_raw(&self) -> String {
        let Some(p) = &self.preedit else {
            return self.committed.clone();
        };
        let start_b = scalar_to_byte(&self.committed, p.replace.0);
        let end_b = scalar_to_byte(&self.committed, p.replace.1);
        let mut out = String::with_capacity(self.committed.len() + p.text.len());
        out.push_str(&self.committed[..start_b]);
        out.push_str(&p.text);
        out.push_str(&self.committed[end_b..]);
        out
    }

    pub(super) fn safe_display(&self) -> String {
        // display_safe with usize::MAX maps every scalar 1:1 so offsets remain exact.
        display_safe(&self.composed_raw(), usize::MAX)
    }

    pub(super) fn marked_range(&self) -> Option<(usize, usize)> {
        let p = self.preedit.as_ref()?;
        let len = p.text.chars().count();
        (len > 0).then_some((p.replace.0, p.replace.0 + len))
    }

    pub(super) fn active_caret(&self) -> usize {
        match &self.preedit {
            Some(p) => p.replace.0 + p.caret,
            None => self.caret,
        }
    }

    pub(super) fn active_selection(&self) -> (usize, usize) {
        match &self.preedit {
            Some(p) => {
                let c = p.replace.0 + p.caret;
                (c, c)
            }
            None => self.committed_selection(),
        }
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
    text.chars().take(max).collect()
}

pub(super) fn scalar_to_byte(text: &str, scalar_index: usize) -> usize {
    text.char_indices()
        .nth(scalar_index)
        .map_or(text.len(), |(b, _)| b)
}
