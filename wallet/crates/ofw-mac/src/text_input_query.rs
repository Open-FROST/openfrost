//! This module queries [`A11ySnapshot`] text metadata for `NSTextInputClient` callbacks.

use ofw_ui::{A11ySnapshot, Rect};

use crate::text_input::{
    scalar_range_to_utf16, slice_utf16_range, utf16_offset_to_scalar, ImeState, Utf16Range,
};

const FALLBACK_CARET_HEIGHT: f32 = 20.0;

pub(crate) fn focused_node(snapshot: &A11ySnapshot) -> Option<&ofw_ui::A11yNode> {
    snapshot.focus.and_then(|id| snapshot.node(id))
}

/// `selected_range_from_snapshot` reads the focused field selection range in UTF-16 code units.
pub fn selected_range_from_snapshot(snapshot: &A11ySnapshot, ime: &ImeState) -> Utf16Range {
    focused_node(snapshot)
        .and_then(|n| n.text.as_ref())
        .map_or_else(
            || ime.selected_range(),
            |info| scalar_range_to_utf16(&info.value, info.selection),
        )
}

/// `marked_range_from_snapshot` reads the active marked range in UTF-16 code units.
pub fn marked_range_from_snapshot(snapshot: &A11ySnapshot, ime: &ImeState) -> Utf16Range {
    if !ime.has_marked_text() {
        return Utf16Range::NOT_FOUND;
    }
    focused_node(snapshot)
        .and_then(|n| n.text.as_ref())
        .and_then(|info| {
            info.marked_range
                .map(|r| scalar_range_to_utf16(&info.value, r))
        })
        .unwrap_or_else(|| ime.marked_range())
}

/// `substring_from_snapshot` returns the focused plain text field substring for `proposed`.
pub fn substring_from_snapshot(
    snapshot: &A11ySnapshot,
    proposed: Utf16Range,
) -> Option<(String, Utf16Range)> {
    let info = focused_node(snapshot)?.text.as_ref()?;
    slice_utf16_range(&info.value, proposed)
}

/// `first_rect_from_snapshot` returns logical view bounds for the IME candidate popup window.
pub fn first_rect_from_snapshot(snapshot: &A11ySnapshot, proposed: Utf16Range) -> Rect {
    let fallback = Rect::new(0.0, 0.0, 1.0, FALLBACK_CARET_HEIGHT);
    let Some(node) = focused_node(snapshot) else {
        return fallback;
    };
    if let Some(info) = &node.text {
        let start = utf16_offset_to_scalar(&info.value, proposed.location);
        let end = utf16_offset_to_scalar(
            &info.value,
            proposed.location.saturating_add(proposed.length),
        );
        if let Some(rect) = info.range_bounds((start, end)).filter(|r| !r.is_empty()) {
            return rect;
        }
    }
    if node.bounds.is_empty() {
        fallback
    } else {
        node.bounds
    }
}
