//! This module registers keyboard handlers and the macOS `NSTextInputClient` protocol on `OFWView`.
//! Custom macOS key bindings have no effect because `doCommandBySelector:` routes commands by key.

use std::ffi::{c_void, CStr};

use crate::app::{self, catch_app_panic};
use crate::app_ime;
use crate::menu::edit_shortcut_command;
use crate::objc::{
    add_method, class, class_addProtocol, ns_string, protocol, sel, send_id_0, Bool, Class, Id,
    NSPoint, NSRange, NSRect, Sel, ENC_BOOL_0, NIL, NO, YES,
};
use crate::objc_msg::{send_id_1_id, send_void_1_id};
use crate::secure::KeyDownPlan;
use crate::text_input::{Utf16Range, NS_NOT_FOUND};
use crate::text_input_ns::{
    event_characters, extract_text_arg, screen_point_to_view, to_ns_range, translate_ns_key,
    view_rect_to_screen,
};

const ENC_INSERT_TEXT: &CStr = c"v@:@{_NSRange=QQ}";
const ENC_DO_COMMAND: &CStr = c"v@::";
const ENC_SET_MARKED: &CStr = c"v@:@{_NSRange=QQ}{_NSRange=QQ}";
const ENC_GET_RANGE: &CStr = c"{_NSRange=QQ}@:";
const ENC_ATTR_SUBSTR: &CStr = c"@@:{_NSRange=QQ}^{_NSRange=QQ}";
const ENC_FIRST_RECT: &CStr = c"{CGRect={CGPoint=dd}{CGSize=dd}}@:{_NSRange=QQ}^{_NSRange=QQ}";
const ENC_CHAR_INDEX: &CStr = c"Q@:{CGPoint=dd}";

/// `register_text_input` attaches keyboard events and all required `NSTextInputClient` methods.
///
/// # Safety
///
/// `cls` must be an un-registered `OFWView` class pair.
pub unsafe fn register_text_input(cls: Class) {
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

/// Invariant: `cls` is an un-registered `OFWView` class pair.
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

/// Invariant: `cls` is an un-registered `OFWView` class pair.
fn register_query_methods(cls: Class) {
    register_range_methods(cls);
    register_geometry_methods(cls);
}

/// Invariant: `cls` is an un-registered `OFWView` class pair.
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

/// Invariant: `cls` is an un-registered `OFWView` class pair.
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

extern "C" fn on_key_down(this: Id, _cmd: Sel, event: Id) {
    catch_app_panic((), || {
        if this.is_null() || event.is_null() {
            return;
        }
        // The press runs inside its own catcher, so a caught panic still ends the `keyDown:` and
        // hands an interrupted outer `keyDown:` its origin back.
        app_ime::key_down(|| catch_app_panic((), || run_key_down(this, event)));
    });
}

fn run_key_down(this: Id, event: Id) {
    // SAFETY: `event` is non-null and AppKit passes a valid key `NSEvent` to `keyDown:`.
    let (key_ev, chars) = unsafe { (translate_ns_key(event, true), event_characters(event)) };
    if let Some(cmd_id) = edit_shortcut_command(key_ev.as_ref()) {
        app::handle_menu_bar_command(cmd_id);
        return;
    }
    if let KeyDownPlan::Direct(batch) = app_ime::key_down_plan(key_ev.clone(), chars.as_deref()) {
        app_ime::discard_composition();
        app_ime::deliver_batch(batch);
        return;
    }
    crate::app_host::reconcile_secure_input();
    app_ime::begin_key_down();
    // SAFETY: `this` and `event` are non-null, and `NSArray.arrayWithObject:` wraps `event` for
    // `NSView.interpretKeyEvents:` with no `STATE` borrow held across re-entrant callbacks.
    unsafe {
        let array = send_id_1_id(class(c"NSArray"), sel(c"arrayWithObject:"), event);
        send_void_1_id(this, sel(c"interpretKeyEvents:"), array);
    }
    app_ime::finish_key_down(key_ev);
}

extern "C" fn on_key_up(_this: Id, _cmd: Sel, event: Id) {
    catch_app_panic((), || {
        if !app_ime::has_marked_text() {
            // SAFETY: AppKit passes a valid key `NSEvent` to `keyUp:`.
            if let Some(ev) = unsafe { translate_ns_key(event, false) } {
                let _ = app::dispatch_event(ev);
            }
        }
    });
}

extern "C" fn on_insert_text(_this: Id, _cmd: Sel, string: Id, replacement: NSRange) {
    catch_app_panic((), || {
        let rep = Utf16Range::new(replacement.location, replacement.length);
        // SAFETY: AppKit passes an `NSString` or `NSAttributedString` to `insertText:`.
        let text = unsafe { extract_text_arg(string) };
        app_ime::insert_text(text, rep);
    });
}

extern "C" fn on_do_command(_this: Id, _cmd: Sel, _selector: Sel) {
    catch_app_panic((), app_ime::do_command);
}

extern "C" fn on_set_marked_text(
    _this: Id,
    _cmd: Sel,
    string: Id,
    selected: NSRange,
    replacement: NSRange,
) {
    catch_app_panic((), || {
        let sel_range = Utf16Range::new(selected.location, selected.length);
        let rep_range = Utf16Range::new(replacement.location, replacement.length);
        // SAFETY: AppKit passes an `NSString` or `NSAttributedString` to `setMarkedText:`.
        let text = unsafe { extract_text_arg(string) };
        app_ime::set_marked_text(text, sel_range, rep_range);
    });
}

extern "C" fn on_unmark_text(_this: Id, _cmd: Sel) {
    catch_app_panic((), app_ime::unmark_text);
}

extern "C" fn on_selected_range(_this: Id, _cmd: Sel) -> NSRange {
    catch_app_panic(to_ns_range(Utf16Range::NOT_FOUND), || {
        to_ns_range(app_ime::selected_range())
    })
}

extern "C" fn on_marked_range(_this: Id, _cmd: Sel) -> NSRange {
    catch_app_panic(to_ns_range(Utf16Range::NOT_FOUND), || {
        to_ns_range(app_ime::marked_range())
    })
}

extern "C" fn on_has_marked_text(_this: Id, _cmd: Sel) -> Bool {
    catch_app_panic(NO, || if app_ime::has_marked_text() { YES } else { NO })
}

extern "C" fn on_attributed_substring(
    _this: Id,
    _cmd: Sel,
    proposed: NSRange,
    actual: *mut NSRange,
) -> Id {
    catch_app_panic(NIL, || {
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
    catch_app_panic(NIL, || {
        // SAFETY: `[NSArray array]` returns an autoreleased empty `NSArray`.
        unsafe { send_id_0(class(c"NSArray"), sel(c"array")) }
    })
}

extern "C" fn on_first_rect(this: Id, _cmd: Sel, range: NSRange, actual: *mut NSRange) -> NSRect {
    catch_app_panic(NSRect::default(), || {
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
        // SAFETY: `this` is the live receiving `OFWView`.
        let local = unsafe { screen_point_to_view(this, point) };
        local.map(app_ime::character_index).unwrap_or(NS_NOT_FOUND)
    })
}

#[cfg(test)]
pub(crate) fn invoke_key_down_raw(this: Id, event: Id) {
    on_key_down(this, sel(c"keyDown:"), event);
}
