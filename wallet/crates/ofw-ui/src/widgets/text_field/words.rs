//! This module computes word-boundary jumps and double-click ranges in Unicode scalar offsets.

/// `prev_word` returns the scalar index of the word boundary preceding `caret`.
pub(super) fn prev_word(text: &str, caret: usize) -> usize {
    let chars: Vec<char> = text.chars().collect();
    let mut i = caret.min(chars.len());
    while i > 0 && !is_word_char(chars[i - 1]) {
        i -= 1;
    }
    while i > 0 && is_word_char(chars[i - 1]) {
        i -= 1;
    }
    i
}

/// `next_word` returns the scalar index of the word boundary following `caret`.
pub(super) fn next_word(text: &str, caret: usize) -> usize {
    let chars: Vec<char> = text.chars().collect();
    let mut i = caret.min(chars.len());
    while i < chars.len() && !is_word_char(chars[i]) {
        i += 1;
    }
    while i < chars.len() && is_word_char(chars[i]) {
        i += 1;
    }
    i
}

/// `word_range_at` returns the scalar range of the word or run covering `pos`.
pub(super) fn word_range_at(text: &str, pos: usize) -> (usize, usize) {
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() {
        return (0, 0);
    }
    let idx = pos.min(chars.len() - 1);
    let class = char_class(chars[idx]);
    let mut start = idx;
    while start > 0 && char_class(chars[start - 1]) == class {
        start -= 1;
    }
    let mut end = idx + 1;
    while end < chars.len() && char_class(chars[end]) == class {
        end += 1;
    }
    (start, end)
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn char_class(c: char) -> u8 {
    if is_word_char(c) {
        0
    } else if c.is_whitespace() {
        1
    } else {
        2
    }
}
