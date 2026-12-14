//! `ns_keys` builds window-less key and mouse `NSEvent`s, sends key events to a headless view's
//! `keyDown:` and `keyUp:`, and mounts the secure and plain probe fields the key tests type into.

use std::ffi::c_char;
use std::mem::transmute;

use super::a11y_objc::{sel, Bool, Id, Point2, Sel, NIL, NO, YES};
use super::a11y_sem_text::{msg_set_id, ns_str};
use super::probe::{Probe, ProbeHandle};
use ofw_mac::a11y::HeadlessA11y;
use ofw_ui::{App, Column, Event, Key, NodeId, Role, Theme};

const NS_EVENT_TYPE_KEY_DOWN: u64 = 10;
const NS_EVENT_TYPE_KEY_UP: u64 = 11;

const NS_EVENT_TYPE_LEFT_MOUSE_UP: u64 = 2;

/// `NS_EVENT_MODIFIER_FLAG_CONTROL` is `NSEventModifierFlagControl`.
pub const NS_EVENT_MODIFIER_FLAG_CONTROL: u64 = 1 << 18;
/// `NS_EVENT_MODIFIER_FLAG_COMMAND` is `NSEventModifierFlagCommand`.
pub const NS_EVENT_MODIFIER_FLAG_COMMAND: u64 = 1 << 20;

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
/// `KEY_X` is `kVK_ANSI_X`, the physical key that types `x`.
pub const KEY_X: KeyCap = KeyCap {
    code: 7,
    chars: "x",
    flags: 0,
};
/// `COMMAND_X` is `kVK_ANSI_X` held with Command, the Edit menu's Cut key equivalent.
pub const COMMAND_X: KeyCap = KeyCap {
    flags: NS_EVENT_MODIFIER_FLAG_COMMAND,
    ..KEY_X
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

/// `key_event` builds an autoreleased `NSEvent` for `cap` without a window. It reports `typed` as
/// its characters and `cap.chars` as its characters ignoring modifiers.
fn key_event(cap: KeyCap, typed: &str, event_type: u64, repeat: bool) -> Id {
    let (typed, unmodified) = (ns_str(typed), ns_str(cap.chars));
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
            typed,
            unmodified,
            if repeat { YES } else { NO },
            cap.code,
        )
    }
}

/// `key_down_event` builds the autoreleased key-down `NSEvent` for `cap`, as an auto-repeat when
/// `repeat` is set.
pub fn key_down_event(cap: KeyCap, repeat: bool) -> Id {
    key_event(cap, cap.chars, NS_EVENT_TYPE_KEY_DOWN, repeat)
}

type MouseEventFn =
    extern "C" fn(Id, Sel, u64, Point2, u64, f64, isize, Id, isize, isize, f64) -> Id;

/// `mouse_event` builds an autoreleased left mouse-up `NSEvent`, as a menu click ends with.
pub fn mouse_event() -> Id {
    // SAFETY: `NSEvent` answers this class method with an autoreleased mouse event, and the cast
    // matches its `NSEventType`, `NSPoint`, flags, time, window, context, event number, click
    // count and `CGFloat` pressure parameters; `CGFloat` is `double` on 64-bit targets.
    unsafe {
        let make: MouseEventFn = transmute(objc_msgSend as *const ());
        make(
            objc_getClass(c"NSEvent".as_ptr()),
            sel(c"mouseEventWithType:location:modifierFlags:timestamp:windowNumber:context:eventNumber:clickCount:pressure:"),
            NS_EVENT_TYPE_LEFT_MOUSE_UP,
            Point2 { x: 0.0, y: 0.0 },
            0,
            0.0,
            0,
            NIL,
            0,
            1,
            0.0,
        )
    }
}

/// `press` sends `keyDown:` for `cap`, as an auto-repeat when `repeat` is set.
pub fn press(host: &HeadlessA11y, cap: KeyCap, repeat: bool) {
    press_typing(host, cap, cap.chars, repeat);
}

/// `press_typing` sends `keyDown:` for `cap` reporting `typed` as its characters while its
/// characters ignoring modifiers stay `cap.chars`, as a dead key held with a modifier can report.
pub fn press_typing(host: &HeadlessA11y, cap: KeyCap, typed: &str, repeat: bool) {
    let ev = key_event(cap, typed, NS_EVENT_TYPE_KEY_DOWN, repeat);
    msg_set_id(host.view(), c"keyDown:", ev);
}

/// `release` sends `keyUp:` for `cap`.
pub fn release(host: &HeadlessA11y, cap: KeyCap) {
    let ev = key_event(cap, cap.chars, NS_EVENT_TYPE_KEY_UP, false);
    msg_set_id(host.view(), c"keyUp:", ev);
}

/// `focus` moves `host`'s focus to `id`.
pub fn focus(host: &mut HeadlessA11y, id: NodeId) {
    assert!(host.with_app(|app| app.set_focus(Some(id)).0));
}

/// `key_events` counts the presses (`pressed`) or releases of `want` that `probe` received.
pub fn key_events(probe: &ProbeHandle, want: Key, pressed: bool) -> usize {
    let events = probe.events.borrow();
    let hit = |ev: &&Event| matches!(ev, Event::Key { key, down, .. } if (*key, *down) == (want, pressed));
    events.iter().filter(hit).count()
}

/// `presses_of` counts the presses of `want` that `probe` received.
pub fn presses_of(probe: &ProbeHandle, want: Key) -> usize {
    key_events(probe, want, true)
}

/// `text_events` counts the `Event::Text` events that `probe` received.
pub fn text_events(probe: &ProbeHandle) -> usize {
    let events = probe.events.borrow();
    events
        .iter()
        .filter(|ev| matches!(ev, Event::Text(_)))
        .count()
}

/// `assert_typed` checks that `probe` received `presses` presses of `ch`, one text event when
/// `text` is not empty and none when it is, and that its text is exactly `text`.
pub fn assert_typed(probe: &ProbeHandle, ch: char, presses: usize, text: &str) {
    assert_eq!(presses_of(probe, Key::Char(ch)), presses, "presses of {ch}");
    assert_eq!(
        text_events(probe),
        usize::from(!text.is_empty()),
        "text events"
    );
    assert_eq!(*probe.text.borrow(), text);
}

/// `secure_and_plain` mounts a secure field and a plain field and focuses the secure one. The
/// headless window starts inactive, so Carbon secure input stays off until `set_active(true)`.
pub fn secure_and_plain() -> (HeadlessA11y, ProbeHandle, ProbeHandle) {
    let (secure_widget, secure) = Probe::new(Role::SecureTextField, "");
    let (plain_widget, plain) = Probe::new(Role::TextField, "");
    let root = Column::new().push(secure_widget).push(plain_widget);
    let mut host = HeadlessA11y::new(App::new(Box::new(root), Theme::light()));
    focus(&mut host, secure.id);
    (host, secure, plain)
}
