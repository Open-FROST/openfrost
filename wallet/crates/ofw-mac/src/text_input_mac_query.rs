//! This module registers and implements read-only `NSTextInputClient` query callbacks on `OFWView`.

use std::ffi::{c_void, CStr};

use crate::app::catch_app_panic;
use crate::app_ime;
use crate::objc::{
    add_method, class, ns_string, sel, send_id_0, Bool, Class, Id, NSPoint, NSRange, NSRect, Sel,
    ENC_BOOL_0, NIL, NO, YES,
};
use crate::objc_msg::send_id_1_id;
use crate::text_input::{Utf16Range, NS_NOT_FOUND};
use crate::text_input_ns::{screen_point_to_view, to_ns_range, view_rect_to_screen};

const ENC_GET_RANGE: &CStr = c"{_NSRange=QQ}@:";
const ENC_ATTR_SUBSTR: &CStr = c"@@:{_NSRange=QQ}^{_NSRange=QQ}";
const ENC_FIRST_RECT: &CStr = c"{CGRect={CGPoint=dd}{CGSize=dd}}@:{_NSRange=QQ}^{_NSRange=QQ}";
const ENC_CHAR_INDEX: &CStr = c"Q@:{CGPoint=dd}";

/// `register_query_methods` attaches read-only `NSTextInputClient` query selectors on `OFWView`.
///
/// # Safety
///
/// `cls` must be an un-registered `OFWView` class pair.
pub(crate) unsafe fn register_query_methods(cls: Class) {
    // SAFETY: Caller guarantees `cls` is an un-registered `OFWView` class pair.
    unsafe {
        register_range_methods(cls);
        register_geometry_methods(cls);
    }
}

/// # Safety
///
/// `cls` must be an un-registered `OFWView` class pair.
unsafe fn register_range_methods(cls: Class) {
    let methods: &[(&CStr, *const c_void, &CStr)] = &[
        (
            c"selectedRange",
            on_selected_range as *const c_void,
            ENC_GET_RANGE,
        ),
        (
            c"markedRange",
            on_marked_range as *const c_void,
            ENC_GET_RANGE,
        ),
        (
            c"hasMarkedText",
            on_has_marked_text as *const c_void,
            ENC_BOOL_0,
        ),
        (
            c"attributedSubstringForProposedRange:actualRange:",
            on_attributed_substring as *const c_void,
            ENC_ATTR_SUBSTR,
        ),
    ];
    for &(name, imp, types) in methods {
        // SAFETY: `cls` is un-registered and each IMP matches its declared ObjC type encoding.
        assert!(unsafe { add_method(cls, name, imp, types) });
    }
}

/// # Safety
///
/// `cls` must be an un-registered `OFWView` class pair.
unsafe fn register_geometry_methods(cls: Class) {
    let methods: &[(&CStr, *const c_void, &CStr)] = &[
        (
            c"validAttributesForMarkedText",
            on_valid_attributes as *const c_void,
            c"@@:",
        ),
        (
            c"firstRectForCharacterRange:actualRange:",
            on_first_rect as *const c_void,
            ENC_FIRST_RECT,
        ),
        (
            c"characterIndexForPoint:",
            on_char_index as *const c_void,
            ENC_CHAR_INDEX,
        ),
    ];
    for &(name, imp, types) in methods {
        // SAFETY: `cls` is un-registered and each IMP matches its declared ObjC type encoding.
        assert!(unsafe { add_method(cls, name, imp, types) });
    }
}

extern "C" fn on_selected_range(this: Id, _cmd: Sel) -> NSRange {
    catch_app_panic(to_ns_range(Utf16Range::NOT_FOUND), || {
        let range = if app_ime::is_live_view(this) {
            app_ime::selected_range()
        } else {
            Utf16Range::NOT_FOUND
        };
        to_ns_range(range)
    })
}

extern "C" fn on_marked_range(this: Id, _cmd: Sel) -> NSRange {
    catch_app_panic(to_ns_range(Utf16Range::NOT_FOUND), || {
        let range = if app_ime::is_live_view(this) {
            app_ime::marked_range()
        } else {
            Utf16Range::NOT_FOUND
        };
        to_ns_range(range)
    })
}

extern "C" fn on_has_marked_text(this: Id, _cmd: Sel) -> Bool {
    catch_app_panic(NO, || {
        if app_ime::is_live_view(this) && app_ime::has_marked_text() {
            YES
        } else {
            NO
        }
    })
}

extern "C" fn on_attributed_substring(
    this: Id,
    _cmd: Sel,
    proposed: NSRange,
    actual: *mut NSRange,
) -> Id {
    catch_app_panic(NIL, || {
        if !app_ime::is_live_view(this) {
            return NIL;
        }
        let req = Utf16Range::new(proposed.location, proposed.length);
        let attr = app_ime::substring(req, |text, got| {
            if !actual.is_null() {
                // SAFETY: AppKit passes null or a valid writable `NSRangePointer`.
                unsafe { *actual = to_ns_range(got) };
            }
            attributed_string(text)
        });
        attr.unwrap_or(NIL)
    })
}

/// `attributed_string` returns an autoreleased `NSAttributedString` holding `text`.
fn attributed_string(text: &str) -> Id {
    let ns = ns_string(text);
    // SAFETY: `NSAttributedString` accepts `alloc`, `initWithString:` and `autorelease`.
    unsafe {
        let alloc = send_id_0(class(c"NSAttributedString"), sel(c"alloc"));
        let attr = send_id_1_id(alloc, sel(c"initWithString:"), ns.as_ptr());
        send_id_0(attr, sel(c"autorelease"))
    }
}

extern "C" fn on_valid_attributes(_this: Id, _cmd: Sel) -> Id {
    catch_app_panic(NIL, || {
        // SAFETY: `[NSArray array]` returns an autoreleased empty `NSArray`.
        unsafe { send_id_0(class(c"NSArray"), sel(c"array")) }
    })
}

extern "C" fn on_first_rect(this: Id, _cmd: Sel, range: NSRange, actual: *mut NSRange) -> NSRect {
    catch_app_panic(NSRect::default(), || {
        if !app_ime::is_live_view(this) {
            return NSRect::default();
        }
        let req = Utf16Range::new(range.location, range.length);
        let (rect, got) = app_ime::first_rect(req);
        if !actual.is_null() {
            // SAFETY: AppKit passes null or a valid writable `NSRangePointer`.
            unsafe { *actual = to_ns_range(got) };
        }
        // SAFETY: `this` is the live receiving `OFWView`.
        unsafe { view_rect_to_screen(this, rect) }
    })
}

extern "C" fn on_char_index(this: Id, _cmd: Sel, point: NSPoint) -> usize {
    catch_app_panic(NS_NOT_FOUND, || {
        if !app_ime::is_live_view(this) {
            return NS_NOT_FOUND;
        }
        // SAFETY: `this` is the live receiving `OFWView`.
        let local = unsafe { screen_point_to_view(this, point) };
        local.map(app_ime::character_index).unwrap_or(NS_NOT_FOUND)
    })
}
