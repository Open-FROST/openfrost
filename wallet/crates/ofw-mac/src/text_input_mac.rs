//! This module registers keyboard handlers and the macOS `NSTextInputClient` protocol on `OFWView`.

use std::ffi::{c_void, CStr};

use ofw_ui::{Event, Rect};

use crate::events::translate_key_event;
use crate::menu::{is_paste_shortcut, CMD_PASTE};
use crate::objc::{
    add_method, catch_panic, class, class_addProtocol, from_ns_string, ns_string, protocol, sel,
    send_id_0, Bool, Class, Id, NSPoint, NSRange, NSRect, Sel, ENC_BOOL_0, NIL, NO, YES,
};
use crate::objc_msg::{
    send_bool_1_sel, send_id_1_id, send_rect_1_rect, send_rect_2_rect_id, send_u16_0, send_u64_0,
    send_void_1_id,
};
use crate::text_input::{Utf16Range, NS_NOT_FOUND};
use crate::{app, app_ime};

const ENC_INSERT_TEXT: &CStr = c"v@:@{_NSRange=QQ}";
const ENC_DO_COMMAND: &CStr = c"v@::";
const ENC_SET_MARKED: &CStr = c"v@:@{_NSRange=QQ}{_NSRange=QQ}";
const ENC_GET_RANGE: &CStr = c"{_NSRange=QQ}@:";
const ENC_ATTR_SUBSTR: &CStr = c"@@:{_NSRange=QQ}^{_NSRange=QQ}";
const ENC_FIRST_RECT: &CStr = c"{CGRect={CGPoint=dd}{CGSize=dd}}@:{_NSRange=QQ}^{_NSRange=QQ}";
const ENC_CHAR_INDEX: &CStr = c"Q@:{CGPoint=dd}";

/// `register_text_input` attaches keyboard events and all required `NSTextInputClient` methods.
pub fn register_text_input(cls: Class) {
    let proto = protocol(c"NSTextInputClient");
    if !proto.is_null() {
        // SAFETY: `cls` is an un-registered class pair and `proto` is a valid runtime protocol.
        unsafe {
            let _ = class_addProtocol(cls, proto);
        }
    }
    register_key_and_edit_methods(cls);
    register_query_methods(cls);
}

fn register_key_and_edit_methods(cls: Class) {
    let methods: &[(&CStr, *const c_void, &CStr)] = &[
        (c"keyDown:", on_key_down as *const c_void, c"v@:@"),
        (c"keyUp:", on_key_up as *const c_void, c"v@:@"),
        (
            c"insertText:replacementRange:",
            on_insert_text as *const c_void,
            ENC_INSERT_TEXT,
        ),
        (
            c"doCommandBySelector:",
            on_do_command as *const c_void,
            ENC_DO_COMMAND,
        ),
        (
            c"setMarkedText:selectedRange:replacementRange:",
            on_set_marked_text as *const c_void,
            ENC_SET_MARKED,
        ),
        (c"unmarkText", on_unmark_text as *const c_void, c"v@:"),
    ];
    for &(name, imp, types) in methods {
        // SAFETY: `cls` is un-registered and each IMP matches its declared ObjC type encoding.
        assert!(unsafe { add_method(cls, name, imp, types) });
    }
}

fn register_query_methods(cls: Class) {
    register_range_methods(cls);
    register_geometry_methods(cls);
}

fn register_range_methods(cls: Class) {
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

fn register_geometry_methods(cls: Class) {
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

fn translate_ns_key(event: Id, down: bool) -> Option<Event> {
    // SAFETY: `event` is a valid key `NSEvent`.
    let (code, flags, chars) = unsafe {
        let code = send_u16_0(event, sel(c"keyCode"));
        let flags = send_u64_0(event, sel(c"modifierFlags"));
        let raw_chars = send_id_0(event, sel(c"charactersIgnoringModifiers"));
        (code, flags, from_ns_string(raw_chars))
    };
    translate_key_event(code, chars.as_deref(), flags, down)
}

fn extract_text_arg(obj: Id) -> String {
    if obj.is_null() {
        return String::new();
    }
    // SAFETY: `insertText:` and `setMarkedText:` pass either `NSString` or `NSAttributedString`.
    unsafe {
        let string_sel = sel(c"string");
        let ns_str = if send_bool_1_sel(obj, sel(c"respondsToSelector:"), string_sel) == YES {
            send_id_0(obj, string_sel)
        } else {
            obj
        };
        from_ns_string(ns_str).unwrap_or_default()
    }
}

fn to_ns_range(range: Utf16Range) -> NSRange {
    NSRange {
        location: range.location,
        length: range.length,
    }
}

fn view_rect_to_screen(view: Id, rect: Rect) -> NSRect {
    let local = NSRect::new(
        f64::from(rect.x),
        f64::from(rect.y),
        f64::from(rect.w),
        f64::from(rect.h),
    );
    // SAFETY: `view` is a live `OFWView` whose window converts view coordinates to screen space.
    unsafe {
        let win = send_id_0(view, sel(c"window"));
        if win.is_null() {
            return local;
        }
        let in_win = send_rect_2_rect_id(view, sel(c"convertRect:toView:"), local, NIL);
        send_rect_1_rect(win, sel(c"convertRectToScreen:"), in_win)
    }
}

extern "C" fn on_key_down(this: Id, _cmd: Sel, event: Id) {
    catch_panic((), || {
        let key_ev = translate_ns_key(event, true);
        if is_paste_shortcut(key_ev.as_ref()) {
            app::handle_menu_bar_command(CMD_PASTE);
            return;
        }
        app_ime::begin_key_down();
        // SAFETY: `NSArray.arrayWithObject:` wraps `event` for `NSView.interpretKeyEvents:`.
        // No `STATE` borrow is held here because AppKit re-enters `NSTextInputClient` callbacks.
        unsafe {
            let array = send_id_1_id(class(c"NSArray"), sel(c"arrayWithObject:"), event);
            send_void_1_id(this, sel(c"interpretKeyEvents:"), array);
        }
        app_ime::finish_key_down(key_ev);
    });
}

extern "C" fn on_key_up(_this: Id, _cmd: Sel, event: Id) {
    catch_panic((), || {
        if !app_ime::has_marked_text() {
            if let Some(ev) = translate_ns_key(event, false) {
                app::dispatch_event(ev);
            }
        }
    });
}

extern "C" fn on_insert_text(_this: Id, _cmd: Sel, string: Id, _replacement: NSRange) {
    catch_panic((), || app_ime::insert_text(extract_text_arg(string)));
}

extern "C" fn on_do_command(_this: Id, _cmd: Sel, _selector: Sel) {
    catch_panic((), app_ime::do_command);
}

extern "C" fn on_set_marked_text(
    _this: Id,
    _cmd: Sel,
    string: Id,
    selected: NSRange,
    _replacement: NSRange,
) {
    catch_panic((), || {
        let range = Utf16Range::new(selected.location, selected.length);
        app_ime::set_marked_text(extract_text_arg(string), range);
    });
}

extern "C" fn on_unmark_text(_this: Id, _cmd: Sel) {
    catch_panic((), app_ime::unmark_text);
}

extern "C" fn on_selected_range(_this: Id, _cmd: Sel) -> NSRange {
    catch_panic(
        NSRange::default(),
        || to_ns_range(app_ime::selected_range()),
    )
}

extern "C" fn on_marked_range(_this: Id, _cmd: Sel) -> NSRange {
    catch_panic(to_ns_range(Utf16Range::NOT_FOUND), || {
        to_ns_range(app_ime::marked_range())
    })
}

extern "C" fn on_has_marked_text(_this: Id, _cmd: Sel) -> Bool {
    catch_panic(NO, || if app_ime::has_marked_text() { YES } else { NO })
}

extern "C" fn on_attributed_substring(
    _this: Id,
    _cmd: Sel,
    proposed: NSRange,
    actual: *mut NSRange,
) -> Id {
    catch_panic(NIL, || {
        let req = Utf16Range::new(proposed.location, proposed.length);
        let Some((text, got)) = app_ime::substring(req) else {
            return NIL;
        };
        if !actual.is_null() {
            // SAFETY: AppKit passes null or a valid writable `NSRangePointer`.
            unsafe { *actual = to_ns_range(got) };
        }
        let ns = ns_string(&text);
        // SAFETY: `NSAttributedString` accepts `alloc`, `initWithString:` and `autorelease`.
        unsafe {
            let alloc = send_id_0(class(c"NSAttributedString"), sel(c"alloc"));
            let attr = send_id_1_id(alloc, sel(c"initWithString:"), ns.as_ptr());
            send_id_0(attr, sel(c"autorelease"))
        }
    })
}

extern "C" fn on_valid_attributes(_this: Id, _cmd: Sel) -> Id {
    catch_panic(NIL, || {
        // SAFETY: `[NSArray array]` returns an autoreleased empty `NSArray`.
        unsafe { send_id_0(class(c"NSArray"), sel(c"array")) }
    })
}

extern "C" fn on_first_rect(this: Id, _cmd: Sel, range: NSRange, actual: *mut NSRange) -> NSRect {
    catch_panic(NSRect::default(), || {
        if !actual.is_null() {
            // SAFETY: AppKit passes null or a valid writable `NSRangePointer`.
            unsafe { *actual = range };
        }
        let req = Utf16Range::new(range.location, range.length);
        view_rect_to_screen(this, app_ime::first_rect(req))
    })
}

extern "C" fn on_char_index(_this: Id, _cmd: Sel, _point: NSPoint) -> usize {
    NS_NOT_FOUND
}
