//! This module holds `Utf16Range` and UTF-16 to Unicode scalar offset conversions.

/// This constant matches Foundation's `NSNotFound` (`NSIntegerMax`) on 64-bit platforms.
pub const NS_NOT_FOUND: usize = isize::MAX as usize;

/// `Utf16Range` mirrors Foundation's `NSRange` in UTF-16 code units.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Utf16Range {
    /// This field holds the starting offset in UTF-16 code units.
    pub location: usize,
    /// This field holds the span length in UTF-16 code units.
    pub length: usize,
}

impl Utf16Range {
    /// This range represents an absent marked or selected range (`{NSNotFound, 0}`).
    pub const NOT_FOUND: Utf16Range = Utf16Range {
        location: NS_NOT_FOUND,
        length: 0,
    };

    /// `new` builds a UTF-16 range from `location` and `length`.
    pub const fn new(location: usize, length: usize) -> Utf16Range {
        Utf16Range { location, length }
    }
}

pub(crate) fn utf16_len(text: &str) -> usize {
    text.chars().map(char::len_utf16).sum()
}

/// `utf16_offset_to_scalar` converts a UTF-16 code unit offset in `text` to a Unicode scalar offset.
pub fn utf16_offset_to_scalar(text: &str, utf16_offset: usize) -> usize {
    let mut units = 0usize;
    for (idx, ch) in text.chars().enumerate() {
        let next = units.saturating_add(ch.len_utf16());
        if utf16_offset < next {
            return idx;
        }
        units = next;
    }
    text.chars().count()
}

/// `scalar_offset_to_utf16` converts a Unicode scalar offset in `text` to a UTF-16 code unit offset.
pub fn scalar_offset_to_utf16(text: &str, scalar_offset: usize) -> usize {
    text.chars().take(scalar_offset).map(char::len_utf16).sum()
}

/// `scalar_range_to_utf16` converts a Unicode scalar `(start, end)` span to a [`Utf16Range`].
pub fn scalar_range_to_utf16(text: &str, range: (usize, usize)) -> Utf16Range {
    let start = scalar_offset_to_utf16(text, range.0);
    let end = scalar_offset_to_utf16(text, range.1.max(range.0));
    Utf16Range::new(start, end.saturating_sub(start))
}

/// `slice_utf16_range` slices `text` by `proposed`, clamping and snapping to scalar boundaries.
pub fn slice_utf16_range(text: &str, proposed: Utf16Range) -> Option<(String, Utf16Range)> {
    let total = utf16_len(text);
    if proposed.location == NS_NOT_FOUND || proposed.location > total {
        return None;
    }
    let want_end = proposed.location.saturating_add(proposed.length).min(total);
    let (start_byte, start_u16) = snap_start_utf16(text, proposed.location);
    let (end_byte, end_u16) = snap_end_utf16(text, want_end, start_byte, start_u16);
    Some((
        text[start_byte..end_byte].to_string(),
        Utf16Range::new(start_u16, end_u16.saturating_sub(start_u16)),
    ))
}

fn snap_start_utf16(text: &str, target: usize) -> (usize, usize) {
    let mut u16_pos = 0;
    for (byte_idx, ch) in text.char_indices() {
        let next = u16_pos + ch.len_utf16();
        if target < next {
            return (byte_idx, u16_pos);
        }
        u16_pos = next;
    }
    (text.len(), u16_pos)
}

fn snap_end_utf16(text: &str, target: usize, min_byte: usize, min_u16: usize) -> (usize, usize) {
    if target <= min_u16 {
        return (min_byte, min_u16);
    }
    let mut u16_pos = min_u16;
    for (rel_byte, ch) in text[min_byte..].char_indices() {
        u16_pos += ch.len_utf16();
        let after_byte = min_byte + rel_byte + ch.len_utf8();
        if u16_pos >= target {
            return (after_byte, u16_pos);
        }
    }
    (text.len(), u16_pos)
}
