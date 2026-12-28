//! Convert the current input document to UTF-16 for `NSTextInputClient` callbacks.

use ofw_ui::{A11yNode, A11ySnapshot, Point, Rect, States, TextInfo};

use crate::text_input::{
    scalar_offset_to_utf16, scalar_range_to_utf16, ImeState, Utf16Range, NS_NOT_FOUND,
};
use crate::text_input_utf16::{utf16_byte_span, utf16_len, utf16_range_to_scalars};

const FALLBACK_CARET_HEIGHT: f32 = 20.0;

pub(crate) fn focused_node(snapshot: &A11ySnapshot) -> Option<&ofw_ui::A11yNode> {
    snapshot.focus.and_then(|id| snapshot.node(id))
}

/// `rejects_preedit` reports whether `node`, which published no marked range, shows that it
/// cannot take a preedit. A field that sets its text through an action shows it only when it
/// publishes `TextInfo`, so an editable field without `TextInfo` may still take one.
pub(crate) fn rejects_preedit(node: &A11yNode) -> bool {
    (node.text.is_some() && node.actions.set_text) || cannot_edit(node)
}

/// `cannot_edit` reports whether `node` is not editable, read-only or disabled.
pub(crate) fn cannot_edit(node: &A11yNode) -> bool {
    !node.states.contains(States::EDITABLE)
        || node.states.contains(States::READ_ONLY)
        || node.states.contains(States::DISABLED)
}

/// Input methods borrow raw text from an ordinary field. Custom widgets
/// can supply a document directly in their published text metadata.
pub trait ImeSource {
    /// A single-line field displays line breaks as visible cells.
    fn single_line(&self) -> bool {
        false
    }

    /// Return the current document in scalar coordinates.
    fn text(&self) -> Option<&TextInfo>;
    /// Limit point queries to the visible part of the document.
    fn visible_bounds(&self) -> Option<Rect> {
        self.bounds()
    }
    /// Return the focused widget bounds when available.
    fn bounds(&self) -> Option<Rect>;
}

impl ImeSource for ofw_ui::ImeText {
    fn single_line(&self) -> bool {
        true
    }

    fn text(&self) -> Option<&TextInfo> {
        Some(self.info())
    }

    fn visible_bounds(&self) -> Option<Rect> {
        Some(self.visible_bounds())
    }

    fn bounds(&self) -> Option<Rect> {
        Some(self.bounds())
    }
}

impl ImeSource for A11ySnapshot {
    fn text(&self) -> Option<&TextInfo> {
        if self.is_secure_focus() {
            return None;
        }
        focused_node(self)?.text.as_ref()
    }

    fn visible_bounds(&self) -> Option<Rect> {
        let node = focused_node(self)?;
        let clip = node.clip.unwrap_or(node.bounds);
        Some(node.bounds.intersect(clip).unwrap_or(Rect::ZERO))
    }

    fn bounds(&self) -> Option<Rect> {
        Some(focused_node(self)?.bounds)
    }
}

pub(crate) fn replacement_range(
    source: &dyn ImeSource,
    replacement: Utf16Range,
) -> Option<(usize, usize)> {
    if replacement.location == NS_NOT_FOUND {
        return None;
    }
    Some(utf16_range_to_scalars(&source.text()?.value, replacement))
}

/// `selected_range_from_snapshot` reads the focused field caret or selection in document offsets.
pub fn selected_range_from_snapshot(snapshot: &dyn ImeSource) -> Utf16Range {
    let Some(info) = snapshot.text() else {
        return Utf16Range::NOT_FOUND;
    };
    let span = if info.selection.0 < info.selection.1 {
        info.selection
    } else {
        (info.caret, info.caret)
    };
    scalar_range_to_utf16(&info.value, span)
}

/// `marked_range_from_snapshot` reads the active marked range in UTF-16 document offsets.
pub fn marked_range_from_snapshot(snapshot: &dyn ImeSource, ime: &ImeState) -> Utf16Range {
    let Some(marked) = ime.marked_text() else {
        return Utf16Range::NOT_FOUND;
    };
    let len = utf16_len(marked);
    let Some(info) = snapshot.text() else {
        return Utf16Range::new(0, len);
    };
    if let Some(range) = info.marked_range {
        let utf16 = scalar_range_to_utf16(&info.value, range);
        if utf16.length > 0 {
            return utf16;
        }
    }
    let caret = scalar_offset_to_utf16(&info.value, info.caret);
    Utf16Range::new(caret, len)
}

/// `with_substring` lends `f` the focused field's text in `proposed` and the actual range. It
/// borrows the text from `snapshot`, so no copy exists to wipe.
pub fn with_substring<R>(
    snapshot: &dyn ImeSource,
    proposed: Utf16Range,
    f: impl FnOnce(&str, Utf16Range) -> R,
) -> Option<R> {
    let info = snapshot.text()?;
    let (bytes, got) = utf16_byte_span(&info.value, proposed)?;
    Some(f(&info.value[bytes], got))
}

/// `substring_from_snapshot` returns the focused plain text field substring for `proposed`.
pub fn substring_from_snapshot(
    snapshot: &dyn ImeSource,
    proposed: Utf16Range,
) -> Option<(String, Utf16Range)> {
    with_substring(snapshot, proposed, |text, got| (text.to_owned(), got))
}

/// `first_rect_from_snapshot` returns the first line's logical bounds and actual UTF-16 range.
pub fn first_rect_from_snapshot(
    snapshot: &dyn ImeSource,
    proposed: Utf16Range,
) -> (Rect, Utf16Range) {
    let fallback = Rect::new(0.0, 0.0, 1.0, FALLBACK_CARET_HEIGHT);
    let fallback_node = snapshot
        .bounds()
        .filter(|r| !r.is_empty() && is_valid_ime_rect(*r))
        .unwrap_or(fallback);
    let Some(info) = snapshot.text() else {
        return (fallback_node, Utf16Range::NOT_FOUND);
    };
    resolve_text_first_rect(info, proposed, fallback_node, snapshot.single_line())
}

fn resolve_text_first_rect(
    info: &TextInfo,
    proposed: Utf16Range,
    fallback: Rect,
    single_line: bool,
) -> (Rect, Utf16Range) {
    let len = info.scalar_len();
    let (start, end) = clamp_query_span(info, proposed, len);
    if info.char_bounds.is_empty() || end > info.char_bounds.len() {
        return (fallback, scalar_range_to_utf16(&info.value, (start, end)));
    }
    if start == end {
        let actual = scalar_range_to_utf16(&info.value, (start, start));
        let rect = info
            .range_bounds((start, start))
            .filter(|r| is_valid_ime_rect(*r))
            .unwrap_or(fallback);
        return (rect, actual);
    }
    let line_end = if single_line {
        end
    } else {
        first_line_end(info, start, end)
    };
    let actual = scalar_range_to_utf16(&info.value, (start, line_end));
    let rect = union_line_bounds(&info.char_bounds[start..line_end]).unwrap_or(fallback);
    (rect, actual)
}

fn clamp_query_span(info: &TextInfo, proposed: Utf16Range, len: usize) -> (usize, usize) {
    if proposed.location == NS_NOT_FOUND {
        let c = info.caret.min(len);
        return (c, c);
    }
    utf16_range_to_scalars(&info.value, proposed)
}

fn first_line_end(info: &TextInfo, start: usize, end: usize) -> usize {
    let first = info.char_bounds[start];
    let mut chars = info.value.chars().skip(start);
    let mut prev_char = chars.next().unwrap_or('\0');
    for (idx, ch) in ((start + 1)..end).zip(chars) {
        if prev_char == '\n' || prev_char == '\r' || !same_line(first, info.char_bounds[idx]) {
            return idx;
        }
        prev_char = ch;
    }
    end
}

fn same_line(first: Rect, cell: Rect) -> bool {
    (cell.y - first.y).abs() < first.h.max(cell.h) * 0.5
}

fn is_valid_ime_rect(rect: Rect) -> bool {
    rect.origin().is_finite()
        && rect.size().is_finite()
        && rect.right().is_finite()
        && rect.bottom().is_finite()
        && rect.w >= 0.0
        && rect.h > 0.0
}

fn union_line_bounds(cells: &[Rect]) -> Option<Rect> {
    let mut valid = cells.iter().copied().filter(|r| is_valid_ime_rect(*r));
    let first = valid.next()?;
    let union = valid.fold(first, |acc, r| {
        let (x0, y0) = (acc.x.min(r.x), acc.y.min(r.y));
        let (x1, y1) = (acc.right().max(r.right()), acc.bottom().max(r.bottom()));
        Rect::new(x0, y0, x1 - x0, y1 - y0)
    });
    is_valid_ime_rect(union).then_some(union)
}

/// `character_index_from_snapshot` returns the UTF-16 offset of the character holding `point`.
pub fn character_index_from_snapshot(snapshot: &dyn ImeSource, point: Point) -> usize {
    let Some(info) = snapshot.text() else {
        return NS_NOT_FOUND;
    };
    if snapshot
        .visible_bounds()
        .is_some_and(|b| !b.contains(point))
    {
        return NS_NOT_FOUND;
    }
    let Some(scalar_idx) = info.char_bounds.iter().position(|r| r.contains(point)) else {
        return NS_NOT_FOUND;
    };
    scalar_offset_to_utf16(&info.value, scalar_idx)
}
