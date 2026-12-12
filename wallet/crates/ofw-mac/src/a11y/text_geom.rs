//! This module implements geometry-based UTF-16 `NSAccessibility` text selectors.

use std::ffi::{c_void, CStr};

use ofw_ui::{A11yNode, Rect, TextInfo};

use crate::a11y::objc_ext::retain_owned;
use crate::a11y::runtime::add_methods;
use crate::a11y::text::{with_plain_text, NOT_FOUND_RANGE};
use crate::objc::{catch_panic, Class, Id, NSPoint, NSRange, NSRect, OwnedObj, Sel};
use crate::text_input::{scalar_range_to_utf16, utf16_range_to_scalars, Utf16Range, NS_NOT_FOUND};
use crate::text_input_ns::{screen_point_to_view, to_ns_range, view_rect_to_screen};
use crate::text_input_utf16::utf16_len;

const ENC_RANGE_FOR_POS: &CStr = c"{_NSRange=QQ}@:{CGPoint=dd}";
const ENC_FRAME_FOR_RANGE: &CStr = c"{CGRect={CGPoint=dd}{CGSize=dd}}@:{_NSRange=QQ}";

const TEXT_GEOM_METHODS: &[(&CStr, *const c_void, &CStr)] = &[
    (
        c"accessibilityRangeForPosition:",
        on_range_for_pos as *const c_void,
        ENC_RANGE_FOR_POS,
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

pub(crate) fn visible_utf16_range(node: &A11yNode, info: &TextInfo) -> NSRange {
    let clip = node.clip.unwrap_or(node.bounds);
    let has_cells = !clip.is_empty()
        && info.char_bounds.len() == info.scalar_len()
        && !info.char_bounds.is_empty();
    if has_cells {
        let mut first = None;
        let mut last = 0;
        for (idx, rect) in info.char_bounds.iter().enumerate() {
            if rect.intersect(clip).is_some() {
                first.get_or_insert(idx);
                last = idx;
            }
        }
        if let Some(start) = first {
            return to_ns_range(scalar_range_to_utf16(&info.value, (start, last + 1)));
        }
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
    let view = with_plain_text(this, |_, _, view| view)?;
    // SAFETY: `view` is null or the live `OFWView` owned by `STATE` on this thread.
    Some(unsafe { retain_owned(view) })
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
        with_plain_text(this, |_, info, _| {
            let idx = info.char_bounds.iter().position(|r| r.contains(local))?;
            Some(to_ns_range(scalar_range_to_utf16(
                &info.value,
                (idx, idx + 1),
            )))
        })
        .flatten()
        .unwrap_or(NOT_FOUND_RANGE)
    })
}

fn frame_for_range_rect(node: &A11yNode, info: &TextInfo, range: NSRange) -> Option<Rect> {
    if range.location == NS_NOT_FOUND || range.location > utf16_len(&info.value) {
        return None;
    }
    let req = Utf16Range::new(range.location, range.length);
    let span = utf16_range_to_scalars(&info.value, req);
    let rect = info
        .range_bounds(span)
        .filter(|r| is_valid_rect(*r))
        .unwrap_or(node.bounds);
    is_valid_rect(rect).then_some(rect)
}

extern "C" fn on_frame_for_range(this: Id, _cmd: Sel, range: NSRange) -> NSRect {
    catch_panic(NSRect::default(), || {
        let geom = with_plain_text(this, |node, info, view| {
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
