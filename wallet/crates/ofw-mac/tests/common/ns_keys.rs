//! `ns_keys` builds window-less key `NSEvent`s and sends them to a headless view's `keyDown:` and
//! `keyUp:`.

use std::ffi::c_char;
use std::mem::transmute;

use super::a11y_objc::{sel, Bool, Id, Point2, Sel, NIL, NO, YES};
use super::a11y_sem_text::{msg_set_id, ns_str};
use ofw_mac::a11y::HeadlessA11y;

const NS_EVENT_TYPE_KEY_DOWN: u64 = 10;
const NS_EVENT_TYPE_KEY_UP: u64 = 11;

/// `NS_EVENT_MODIFIER_FLAG_CONTROL` is `NSEventModifierFlagControl`.
pub const NS_EVENT_MODIFIER_FLAG_CONTROL: u64 = 1 << 18;

/// `KeyCap` names one physical key, the characters AppKit reports for it and the modifier flags
/// held with it.
#[derive(Clone, Copy)]
pub struct KeyCap {
    pub code: u16,
    pub chars: &'static str,
    pub flags: u64,
}

/// `KEY_A` is `kVK_ANSI_A`, the physical key that types `a`.
pub const KEY_A: KeyCap = KeyCap {
    code: 0,
    chars: "a",
    flags: 0,
};
/// `KEY_DELETE` is `kVK_Delete`, the Backspace key on Mac keyboards.
pub const KEY_DELETE: KeyCap = KeyCap {
    code: 51,
    chars: "\u{7f}",
    flags: 0,
};
/// `CONTROL_K` is `kVK_ANSI_K` held with Control, a shortcut rather than typing.
pub const CONTROL_K: KeyCap = KeyCap {
    code: 40,
    chars: "k",
    flags: NS_EVENT_MODIFIER_FLAG_CONTROL,
};

#[link(name = "objc")]
extern "C" {
    fn objc_getClass(name: *const c_char) -> Id;
    fn objc_msgSend();
}

type KeyEventFn = extern "C" fn(Id, Sel, u64, Point2, u64, f64, isize, Id, Id, Id, Bool, u16) -> Id;

/// `key_event` builds an autoreleased `NSEvent` for `cap` without a window.
fn key_event(cap: KeyCap, event_type: u64, repeat: bool) -> Id {
    let chars = ns_str(cap.chars);
    // SAFETY: `NSEvent` answers this class method with an autoreleased key event, and the cast
    // matches its `NSEventType`, `NSPoint`, flags, time, window, context, two strings, `BOOL` and
    // `unsigned short` parameters.
    unsafe {
        let make: KeyEventFn = transmute(objc_msgSend as *const ());
        make(
            objc_getClass(c"NSEvent".as_ptr()),
            sel(c"keyEventWithType:location:modifierFlags:timestamp:windowNumber:context:characters:charactersIgnoringModifiers:isARepeat:keyCode:"),
            event_type,
            Point2 { x: 0.0, y: 0.0 },
            cap.flags,
            0.0,
            0,
            NIL,
            chars,
            chars,
            if repeat { YES } else { NO },
            cap.code,
        )
    }
}

/// `press` sends `keyDown:` for `cap`, as an auto-repeat when `repeat` is set.
pub fn press(host: &HeadlessA11y, cap: KeyCap, repeat: bool) {
    let ev = key_event(cap, NS_EVENT_TYPE_KEY_DOWN, repeat);
    msg_set_id(host.view(), c"keyDown:", ev);
}

/// `release` sends `keyUp:` for `cap`.
pub fn release(host: &HeadlessA11y, cap: KeyCap) {
    let ev = key_event(cap, NS_EVENT_TYPE_KEY_UP, false);
    msg_set_id(host.view(), c"keyUp:", ev);
}
