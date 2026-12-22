//! This module implements UTF-16 `NSAccessibility` text range and content selectors.

use std::ffi::{c_void, CStr};

use ofw_ui::{A11yAction, A11yNode, A11ySnapshot, Role, States, TextInfo};

use crate::a11y::objc_ext::ns_string_autoreleased;
use crate::a11y::runtime::{add_methods, with_live_node};
use crate::a11y::text_geom::{snap_to_composed, visible_utf16_range};
use crate::a11y::tree::in_modal_scope;
use crate::app::catch_app_panic;
use crate::app_host::perform_a11y_action;
use crate::objc::{catch_panic, Class, Id, NSRange, Sel, NIL};
use crate::text_input::{
    scalar_range_to_utf16, slice_utf16_range, utf16_offset_to_scalar, utf16_range_to_scalars,
    Utf16Range, NS_NOT_FOUND,
};
use crate::text_input_ns::to_ns_range;
use crate::text_input_utf16::utf16_len;

const ENC_RANGE_0: &CStr = c"{_NSRange=QQ}@:";
const ENC_RANGE_1_I: &CStr = c"{_NSRange=QQ}@:q";
const ENC_SET_RANGE: &CStr = c"v@:{_NSRange=QQ}";
const ENC_STR_FOR_RANGE: &CStr = c"@@:{_NSRange=QQ}";

pub(crate) const NOT_FOUND_RANGE: NSRange = NSRange {
    location: NS_NOT_FOUND,
    length: 0,
};

const TEXT_METHODS: &[(&CStr, *const c_void, &CStr)] = &[
    (
        c"accessibilityNumberOfCharacters",
        on_num_chars as *const c_void,
        c"q@:",
    ),
    (
        c"accessibilitySelectedText",
        on_selected_text as *const c_void,
        c"@@:",
    ),
    (
        c"accessibilitySelectedTextRange",
        on_selected_range as *const c_void,
        ENC_RANGE_0,
    ),
    (
        c"setAccessibilitySelectedTextRange:",
        on_set_selected_range as *const c_void,
        ENC_SET_RANGE,
    ),
    (
        c"accessibilityVisibleCharacterRange",
        on_visible_range as *const c_void,
        ENC_RANGE_0,
    ),
    (
        c"accessibilityInsertionPointLineNumber",
        on_caret_line as *const c_void,
        c"q@:",
    ),
    (
        c"accessibilityStringForRange:",
        on_string_for_range as *const c_void,
        ENC_STR_FOR_RANGE,
    ),
    (
        c"accessibilityLineForIndex:",
        on_line_for_index as *const c_void,
        c"q@:q",
    ),
    (
        c"accessibilityRangeForLine:",
        on_range_for_line as *const c_void,
        ENC_RANGE_1_I,
    ),
];

/// `register_text_methods` attaches UTF-16 `NSAccessibility` text selectors on `OFAccessibilityElement`.
///
/// # Safety
///
/// `cls` must be an un-registered `OFAccessibilityElement` class pair.
pub(crate) unsafe fn register_text_methods(cls: Class) {
    // SAFETY: Caller guarantees `cls` is un-registered and every IMP matches its encoding.
    unsafe { add_methods(cls, TEXT_METHODS) };
}

/// `with_plain_text` guards every text IMP so `Role::SecureTextField` and non-text nodes fail closed.
pub(crate) fn with_plain_text<R>(
    this: Id,
    f: impl FnOnce(&A11ySnapshot, &A11yNode, &TextInfo, Id) -> R,
) -> Option<R> {
    with_live_node(this, |state, snap, node| {
        if node.role == Role::SecureTextField {
            return None;
        }
        let info = node.text.as_ref()?;
        // Keep scalar offsets stable. Line queries use the original CR and LF
        // positions, but every UTF-16 offset refers to the filtered string.
        let safe = ofw_ui::display_safe(&info.value, usize::MAX);
        if safe == info.value {
            return Some(f(snap, node, info, state.view));
        }
        let mut filtered = info.clone();
        filtered.value = safe;
        Some(f(snap, node, &filtered, state.view))
    })
    .flatten()
}

fn normalized_selection(info: &TextInfo) -> (usize, usize) {
    let len = info.scalar_len();
    let (s, e) = (info.selection.0.min(len), info.selection.1.min(len));
    if s < e {
        (s, e)
    } else {
        let caret = info.caret.min(len);
        (caret, caret)
    }
}

fn line_spans_scalars(text: &str) -> Vec<(usize, usize)> {
    let chars: Vec<char> = text.chars().collect();
    let mut spans = Vec::new();
    let mut start = 0usize;
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] == '\r' {
            let step = if chars.get(i + 1) == Some(&'\n') {
                2
            } else {
                1
            };
            spans.push((start, i + step));
            i += step;
            start = i;
        } else if chars[i] == '\n' {
            spans.push((start, i + 1));
            i += 1;
            start = i;
        } else {
            i += 1;
        }
    }
    spans.push((start, chars.len()));
    spans
}

fn line_number_at_scalar(text: &str, scalar_offset: usize) -> isize {
    let spans = line_spans_scalars(text);
    for (idx, &(start, end)) in spans.iter().enumerate() {
        if scalar_offset < end || (idx + 1 == spans.len() && scalar_offset >= start) {
            return idx.min(isize::MAX as usize) as isize;
        }
    }
    0
}

extern "C" fn on_num_chars(this: Id, _cmd: Sel) -> isize {
    catch_panic(0, || {
        with_plain_text(this, |_, _, info, _| {
            utf16_len(&info.value).min(isize::MAX as usize) as isize
        })
        .unwrap_or(0)
    })
}

extern "C" fn on_selected_text(this: Id, _cmd: Sel) -> Id {
    catch_panic(NIL, || {
        let selected = with_plain_text(this, |_, _, info, _| {
            let span = normalized_selection(info);
            info.slice(span).unwrap_or("").to_owned()
        });
        selected
            .as_deref()
            .map(ns_string_autoreleased)
            .unwrap_or(NIL)
    })
}

extern "C" fn on_selected_range(this: Id, _cmd: Sel) -> NSRange {
    catch_panic(NOT_FOUND_RANGE, || {
        with_plain_text(this, |_, _, info, _| {
            let span = normalized_selection(info);
            to_ns_range(scalar_range_to_utf16(&info.value, span))
        })
        .unwrap_or(NOT_FOUND_RANGE)
    })
}

fn plan_selected_range(
    snap: &A11ySnapshot,
    node: &A11yNode,
    info: &TextInfo,
    range: NSRange,
) -> Option<(ofw_ui::NodeId, A11yAction)> {
    let total = utf16_len(&info.value);
    if node.states.contains(States::READ_ONLY)
        || node.states.contains(States::DISABLED)
        || node.states.contains(States::INACCESSIBLE)
        || !in_modal_scope(snap, node.id)
        || range.location > total
        || range.length > total - range.location
    {
        return None;
    }
    let req = snap_to_composed(&info.value, Utf16Range::new(range.location, range.length));
    let (start, end) = utf16_range_to_scalars(&info.value, req);
    let action = if start == end {
        A11yAction::SetCaret(start)
    } else {
        A11yAction::SetSelection(start, end)
    };
    Some((node.id, action))
}

extern "C" fn on_set_selected_range(this: Id, _cmd: Sel, range: NSRange) {
    catch_app_panic((), || {
        if range.location == NS_NOT_FOUND {
            return;
        }
        let target = with_plain_text(this, |snap, node, info, _| {
            plan_selected_range(snap, node, info, range)
        })
        .flatten();
        if let Some((id, action)) = target {
            let _ = perform_a11y_action(id, action, None);
        }
    });
}

extern "C" fn on_visible_range(this: Id, _cmd: Sel) -> NSRange {
    catch_panic(NOT_FOUND_RANGE, || {
        with_plain_text(this, |_, node, info, _| visible_utf16_range(node, info))
            .unwrap_or(NOT_FOUND_RANGE)
    })
}

extern "C" fn on_caret_line(this: Id, _cmd: Sel) -> isize {
    catch_panic(0, || {
        with_plain_text(this, |_, node, info, _| {
            let lines = &node.text.as_ref().expect("plain text").value;
            line_number_at_scalar(lines, info.caret.min(info.scalar_len()))
        })
        .unwrap_or(0)
    })
}

extern "C" fn on_string_for_range(this: Id, _cmd: Sel, range: NSRange) -> Id {
    catch_panic(NIL, || {
        let req = Utf16Range::new(range.location, range.length);
        let text = with_plain_text(this, |_, _, info, _| {
            slice_utf16_range(&info.value, req).map(|(slice, _)| slice)
        })
        .flatten();
        text.as_deref().map(ns_string_autoreleased).unwrap_or(NIL)
    })
}

extern "C" fn on_line_for_index(this: Id, _cmd: Sel, index: isize) -> isize {
    catch_panic(0, || {
        if index < 0 {
            return 0;
        }
        with_plain_text(this, |_, node, info, _| {
            let idx = index as usize;
            if idx > utf16_len(&info.value) {
                return 0;
            }
            let scalar = utf16_offset_to_scalar(&info.value, idx);
            line_number_at_scalar(&node.text.as_ref().expect("plain text").value, scalar)
        })
        .unwrap_or(0)
    })
}

extern "C" fn on_range_for_line(this: Id, _cmd: Sel, line: isize) -> NSRange {
    catch_panic(NOT_FOUND_RANGE, || {
        if line < 0 {
            return NOT_FOUND_RANGE;
        }
        with_plain_text(this, |_, node, info, _| {
            let spans = line_spans_scalars(&node.text.as_ref()?.value);
            let &span = spans.get(line as usize)?;
            Some(to_ns_range(scalar_range_to_utf16(&info.value, span)))
        })
        .flatten()
        .unwrap_or(NOT_FOUND_RANGE)
    })
}
