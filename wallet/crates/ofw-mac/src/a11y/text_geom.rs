//! This module implements geometry-based UTF-16 `NSAccessibility` text selectors.

use std::ffi::{c_void, CStr};
use std::mem::transmute;

use ofw_ui::{A11yNode, Rect, TextInfo};

use crate::a11y::objc_ext::retain_owned;
use crate::a11y::runtime::add_methods;
use crate::a11y::text::{with_plain_text, NOT_FOUND_RANGE};
use crate::objc::{
    catch_panic, ns_string, objc_msgSend, sel, Class, Id, NSPoint, NSRange, NSRect, OwnedObj, Sel,
};
use crate::text_input::{
    scalar_offset_to_utf16, scalar_range_to_utf16, utf16_range_to_scalars, Utf16Range, NS_NOT_FOUND,
};
use crate::text_input_ns::{screen_point_to_view, to_ns_range, view_rect_to_screen};
use crate::text_input_utf16::utf16_len;

const ENC_RANGE_FOR_POS: &CStr = c"{_NSRange=QQ}@:{CGPoint=dd}";
const ENC_RANGE_FOR_INDEX: &CStr = c"{_NSRange=QQ}@:q";
const ENC_FRAME_FOR_RANGE: &CStr = c"{CGRect={CGPoint=dd}{CGSize=dd}}@:{_NSRange=QQ}";

const TEXT_GEOM_METHODS: &[(&CStr, *const c_void, &CStr)] = &[
    (
        c"accessibilityRangeForPosition:",
        on_range_for_pos as *const c_void,
        ENC_RANGE_FOR_POS,
    ),
    (
        c"accessibilityRangeForIndex:",
        on_range_for_index as *const c_void,
        ENC_RANGE_FOR_INDEX,
    ),
    (
        c"accessibilityFrameForRange:",
        on_frame_for_range as *const c_void,
        ENC_FRAME_FOR_RANGE,
    ),
];

/// `register_text_geom_methods` attaches text geometry selectors on `OFAccessibilityElement`.
///
/// # Safety
///
/// `cls` must be an un-registered `OFAccessibilityElement` class pair.
pub(crate) unsafe fn register_text_geom_methods(cls: Class) {
    // SAFETY: Caller guarantees `cls` is un-registered and every IMP matches its encoding.
    unsafe { add_methods(cls, TEXT_GEOM_METHODS) };
}

fn effective_clip(node: &A11yNode) -> Option<Rect> {
    if node.bounds.is_empty() {
        return None;
    }
    match node.clip {
        Some(clip) => node.bounds.intersect(clip),
        None => Some(node.bounds),
    }
}

pub(crate) fn visible_utf16_range(node: &A11yNode, info: &TextInfo) -> NSRange {
    let Some(clip) = effective_clip(node) else {
        return NSRange {
            location: 0,
            length: 0,
        };
    };
    let has_cells = info.char_bounds.len() == info.scalar_len() && !info.char_bounds.is_empty();
    if has_cells {
        let mut first = None;
        let mut last = 0;
        for (idx, rect) in info.char_bounds.iter().enumerate() {
            if rect.intersect(clip).is_some() {
                first.get_or_insert(idx);
                last = idx;
            }
        }
        return match first {
            Some(start) => to_ns_range(scalar_range_to_utf16(&info.value, (start, last + 1))),
            None => NSRange {
                location: 0,
                length: 0,
            },
        };
    }
    NSRange {
        location: 0,
        length: utf16_len(&info.value),
    }
}

fn is_valid_rect(rect: Rect) -> bool {
    rect.origin().is_finite()
        && rect.size().is_finite()
        && rect.right().is_finite()
        && rect.bottom().is_finite()
        && rect.w >= 0.0
        && rect.h >= 0.0
}

fn retained_text_view(this: Id) -> Option<OwnedObj> {
    let view = with_plain_text(this, |_, _, _, view| view)?;
    // SAFETY: `view` is null or the live `OFWView` owned by `STATE` on this thread.
    Some(unsafe { retain_owned(view) })
}

/// `snap_to_composed` widens `range` to composed character boundaries, so a caret or selection
/// set through accessibility never splits a base character from its combining marks.
pub(crate) fn snap_to_composed(text: &str, range: Utf16Range) -> Utf16Range {
    let start = composed_bound(text, range.location, false);
    let end = if range.length == 0 {
        start
    } else {
        composed_bound(text, range.location.saturating_add(range.length), true)
    };
    Utf16Range::new(start, end.max(start) - start)
}

/// `composed_bound` moves `idx` to the start of the sequence holding it, or with `round_up` to
/// the end of the sequence just before it. Offsets past the text stay unchanged.
fn composed_bound(text: &str, idx: usize, round_up: bool) -> usize {
    let probe = if round_up {
        idx.checked_sub(1)
    } else {
        Some(idx)
    };
    let Some(probe) = probe else {
        return idx;
    };
    let seq = composed_utf16_range(text, probe);
    match (seq.location == NS_NOT_FOUND, round_up) {
        (true, _) => idx,
        (false, false) => seq.location,
        (false, true) => seq.location.saturating_add(seq.length).max(idx),
    }
}

fn composed_utf16_range(text: &str, utf16_idx: usize) -> NSRange {
    let total = utf16_len(text);
    if total == 0 || utf16_idx >= total {
        return NOT_FOUND_RANGE;
    }
    let ns = ns_string(text);
    if ns.as_ptr().is_null() {
        return NOT_FOUND_RANGE;
    }
    // SAFETY: `ns` is a live `NSString` and `utf16_idx < total` satisfies `NSString` bounds.
    unsafe {
        let f: extern "C" fn(Id, Sel, usize) -> NSRange = transmute(objc_msgSend as *const ());
        f(
            ns.as_ptr(),
            sel(c"rangeOfComposedCharacterSequenceAtIndex:"),
            utf16_idx,
        )
    }
}

extern "C" fn on_range_for_pos(this: Id, _cmd: Sel, point: NSPoint) -> NSRange {
    catch_panic(NOT_FOUND_RANGE, || {
        let Some(view) = retained_text_view(this) else {
            return NOT_FOUND_RANGE;
        };
        // SAFETY: `view` is a retained handle to the live `OFWView` (or null).
        let Some(local) = (unsafe { screen_point_to_view(view.as_ptr(), point) }) else {
            return NOT_FOUND_RANGE;
        };
        let hit = with_plain_text(this, |_, node, info, _| {
            let clip = effective_clip(node)?;
            if !clip.contains(local) {
                return None;
            }
            let idx = info
                .char_bounds
                .iter()
                .position(|r| r.contains(local) && r.intersect(clip).is_some())?;
            let off = scalar_offset_to_utf16(&info.value, idx);
            Some((info.value.clone(), off))
        })
        .flatten();
        match hit {
            Some((text, off)) => composed_utf16_range(&text, off),
            None => NOT_FOUND_RANGE,
        }
    })
}

extern "C" fn on_range_for_index(this: Id, _cmd: Sel, index: isize) -> NSRange {
    catch_panic(NOT_FOUND_RANGE, || {
        if index < 0 {
            return NOT_FOUND_RANGE;
        }
        let Some(text) = with_plain_text(this, |_, _, info, _| info.value.clone()) else {
            return NOT_FOUND_RANGE;
        };
        composed_utf16_range(&text, index as usize)
    })
}

fn frame_for_range_rect(node: &A11yNode, info: &TextInfo, range: NSRange) -> Option<Rect> {
    if range.location == NS_NOT_FOUND || range.location > utf16_len(&info.value) {
        return None;
    }
    let clip = effective_clip(node)?;
    let req = Utf16Range::new(range.location, range.length);
    let span = utf16_range_to_scalars(&info.value, req);
    let raw = info.range_bounds(span).filter(|r| is_valid_rect(*r))?;
    let clipped = if raw.w == 0.0 || raw.h == 0.0 {
        clip_degenerate_rect(raw, clip)?
    } else {
        raw.intersect(clip)?
    };
    is_valid_rect(clipped).then_some(clipped)
}

fn clip_degenerate_rect(raw: Rect, clip: Rect) -> Option<Rect> {
    if raw.w == 0.0 && raw.h > 0.0 {
        let x_ok = raw.x >= clip.x && raw.x <= clip.right();
        let y0 = raw.y.max(clip.y);
        let y1 = raw.bottom().min(clip.bottom());
        return (x_ok && y1 > y0).then(|| Rect::new(raw.x, y0, 0.0, y1 - y0));
    }
    if raw.h == 0.0 && raw.w > 0.0 {
        let y_ok = raw.y >= clip.y && raw.y <= clip.bottom();
        let x0 = raw.x.max(clip.x);
        let x1 = raw.right().min(clip.right());
        return (y_ok && x1 > x0).then(|| Rect::new(x0, raw.y, x1 - x0, 0.0));
    }
    let inside =
        raw.x >= clip.x && raw.x <= clip.right() && raw.y >= clip.y && raw.y <= clip.bottom();
    inside.then_some(raw)
}

extern "C" fn on_frame_for_range(this: Id, _cmd: Sel, range: NSRange) -> NSRect {
    catch_panic(NSRect::default(), || {
        let geom = with_plain_text(this, |_, node, info, view| {
            frame_for_range_rect(node, info, range).map(|rect| (rect, view))
        })
        .flatten();
        let Some((rect, raw_view)) = geom else {
            return NSRect::default();
        };
        // SAFETY: `raw_view` is null or the live `OFWView` owned by `STATE` on this thread.
        let view = unsafe { retain_owned(raw_view) };
        // SAFETY: `view` is a retained handle to the live `OFWView` (or null).
        unsafe { view_rect_to_screen(view.as_ptr(), rect) }
    })
}
