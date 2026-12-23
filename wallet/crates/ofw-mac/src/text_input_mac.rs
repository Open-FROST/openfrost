//! This module registers keyboard handlers and the macOS `NSTextInputClient` protocol on `OFWView`.
//! Custom macOS key bindings have no effect because `doCommandBySelector:` routes commands by key.

use std::ffi::{c_void, CStr};

use crate::app::{self, catch_app_panic};
use crate::app_ime;
use crate::app_keys;
use crate::events::press_types_text;
use crate::menu::edit_shortcut_command;
use crate::objc::{add_method, class, class_addProtocol, protocol, sel, Class, Id, NSRange, Sel};
use crate::objc_msg::{send_id_1_id, send_void_1_id};
use crate::secure::KeyDownPlan;
use crate::text_input::Utf16Range;
use crate::text_input_mac_query::register_query_methods;
use crate::text_input_ns::{event_characters, extract_text_arg, key_press, translate_ns_key};
use crate::wipe::WipeOptEvent;

const ENC_INSERT_TEXT: &CStr = c"v@:@{_NSRange=QQ}";
const ENC_DO_COMMAND: &CStr = c"v@::";
const ENC_SET_MARKED: &CStr = c"v@:@{_NSRange=QQ}{_NSRange=QQ}";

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
    // SAFETY: Caller guarantees `cls` is an un-registered `OFWView` class pair.
    unsafe {
        register_key_and_edit_methods(cls);
        register_query_methods(cls);
    }
}

/// # Safety
///
/// `cls` must be an un-registered `OFWView` class pair.
unsafe fn register_key_and_edit_methods(cls: Class) {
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

extern "C" fn on_key_down(this: Id, _cmd: Sel, event: Id) {
    catch_app_panic((), || {
        if this.is_null() || event.is_null() || !app_ime::is_live_view(this) {
            return;
        }
        // The press runs inside its own catcher, so a caught panic still ends the `keyDown:` and
        // hands an interrupted outer `keyDown:` its origin back.
        app_ime::key_down(|| catch_app_panic((), || run_key_down(this, event)));
    });
}

fn run_key_down(this: Id, event: Id) {
    // SAFETY: `event` is non-null and AppKit passes a valid key `NSEvent` to `keyDown:`.
    let (press, key_ev, chars) = unsafe {
        (
            key_press(event),
            translate_ns_key(event, true),
            event_characters(event),
        )
    };
    // The translated key is a keystroke, so it is wiped on every path, unwinding included.
    let key_ev = WipeOptEvent(key_ev);
    // Only a press whose key code and modifiers type text hands its characters to a secure field.
    let typing = press.filter(|p| press_types_text(p.code, p.mods));
    let plan = app_ime::key_down_plan(key_ev.0.clone(), typing.and(chars.as_deref()));
    drop(chars);
    // The one tracker call: a refused press or repeat returns here, and its batch drops wiped.
    let admitted = press.and_then(|press| app_keys::admit_key_down(press, plan));
    let Some(plan) = admitted else {
        return;
    };
    if let Some(cmd_id) = edit_shortcut_command(key_ev.0.as_ref()) {
        app::handle_menu_bar_command(cmd_id);
        return;
    }
    if let KeyDownPlan::Direct(batch) = plan {
        app_ime::deliver_direct_secure(batch);
        return;
    }
    interpret_key_down(this, event, key_ev);
}

fn interpret_key_down(this: Id, event: Id, mut key_ev: WipeOptEvent) {
    crate::app_host::reconcile_secure_input();
    if !app_ime::begin_key_down(key_ev.0.as_ref()) {
        return;
    }
    // SAFETY: `this` and `event` are non-null, and `NSArray.arrayWithObject:` wraps `event` for
    // `NSView.interpretKeyEvents:` with no `STATE` borrow held across re-entrant callbacks.
    unsafe {
        let array = send_id_1_id(class(c"NSArray"), sel(c"arrayWithObject:"), event);
        send_void_1_id(this, sel(c"interpretKeyEvents:"), array);
    }
    app_ime::finish_key_down(key_ev.0.take());
}

extern "C" fn on_key_up(this: Id, _cmd: Sel, event: Id) {
    catch_app_panic((), || {
        if event.is_null() || !app_ime::is_live_view(this) {
            return;
        }
        // SAFETY: AppKit passes a valid key `NSEvent` to `keyUp:`.
        let (press, ev) = unsafe { (key_press(event), translate_ns_key(event, false)) };
        let mut ev = WipeOptEvent(ev);
        // Every release ends its tracked press, also one whose key no longer translates.
        let allowed = press.is_some_and(app_keys::allow_key_up);
        let Some(ev) = ev.0.as_mut() else {
            return;
        };
        if allowed && !app_ime::has_marked_text() {
            let _ = app::dispatch_event_mut(ev);
        }
    });
}

extern "C" fn on_insert_text(this: Id, _cmd: Sel, string: Id, replacement: NSRange) {
    catch_app_panic((), || {
        if !app_ime::is_live_view(this) {
            return;
        }
        let rep = Utf16Range::new(replacement.location, replacement.length);
        // SAFETY: AppKit passes an `NSString` or `NSAttributedString` to `insertText:`.
        let Some(text) = (unsafe { extract_text_arg(string) }) else {
            return;
        };
        app_ime::insert_text(text, rep);
    });
}

extern "C" fn on_do_command(this: Id, _cmd: Sel, _selector: Sel) {
    catch_app_panic((), || {
        if app_ime::is_live_view(this) {
            app_ime::do_command();
        }
    });
}

extern "C" fn on_set_marked_text(
    this: Id,
    _cmd: Sel,
    string: Id,
    selected: NSRange,
    replacement: NSRange,
) {
    catch_app_panic((), || {
        if !app_ime::is_live_view(this) {
            return;
        }
        let sel_range = Utf16Range::new(selected.location, selected.length);
        let rep_range = Utf16Range::new(replacement.location, replacement.length);
        // SAFETY: AppKit passes an `NSString` or `NSAttributedString` to `setMarkedText:`.
        let Some(text) = (unsafe { extract_text_arg(string) }) else {
            return;
        };
        app_ime::set_marked_text(text, sel_range, rep_range);
    });
}

extern "C" fn on_unmark_text(this: Id, _cmd: Sel) {
    catch_app_panic((), || {
        if app_ime::is_live_view(this) {
            app_ime::unmark_text();
        }
    });
}

#[cfg(test)]
pub(crate) fn invoke_key_down_raw(this: Id, event: Id) {
    on_key_down(this, sel(c"keyDown:"), event);
}
