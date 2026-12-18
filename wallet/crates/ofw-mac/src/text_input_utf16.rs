//! This module holds `Utf16Range` and UTF-16 to Unicode scalar offset conversions.

use std::ops::Range;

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

fn utf16_offset_ceil(text: &str, utf16_offset: usize) -> usize {
    let mut units = 0usize;
    for (idx, ch) in text.chars().enumerate() {
        if utf16_offset <= units {
            return idx;
        }
        units = units.saturating_add(ch.len_utf16());
    }
    text.chars().count()
}

/// `utf16_range_to_scalars` maps `range` onto Unicode scalar indices in `text`.
/// Nonempty ranges expand outward so start rounds down and end rounds up, while empty ranges stay
/// empty at the rounded-down start.
pub fn utf16_range_to_scalars(text: &str, range: Utf16Range) -> (usize, usize) {
    let start = utf16_offset_to_scalar(text, range.location);
    if range.length == 0 {
        return (start, start);
    }
    let raw_end = range.location.saturating_add(range.length);
    let end = utf16_offset_ceil(text, raw_end).max(start);
    (start, end)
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

/// `slice_utf16_range` copies the part of `text` that `proposed` names, clamped and snapped to
/// scalar boundaries, into an exactly sized string.
pub fn slice_utf16_range(text: &str, proposed: Utf16Range) -> Option<(String, Utf16Range)> {
    utf16_byte_span(text, proposed).map(|(bytes, got)| (text[bytes].to_owned(), got))
}

/// `utf16_byte_span` resolves `proposed` in `text` to a byte range and the actual UTF-16 range,
/// clamping and snapping to scalar boundaries.
pub fn utf16_byte_span(text: &str, proposed: Utf16Range) -> Option<(Range<usize>, Utf16Range)> {
    let total = utf16_len(text);
    if proposed.location == NS_NOT_FOUND || proposed.location > total {
        return None;
    }
    let span = utf16_range_to_scalars(text, proposed);
    let byte_at = |scalar: usize| {
        text.char_indices()
            .nth(scalar)
            .map_or(text.len(), |(at, _)| at)
    };
    let bytes = byte_at(span.0)..byte_at(span.1.max(span.0));
    Some((bytes, scalar_range_to_utf16(text, span)))
}
