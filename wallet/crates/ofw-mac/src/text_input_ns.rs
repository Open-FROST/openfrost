//! This module extracts AppKit key, string and geometry values for `NSTextInputClient` callbacks.

use ofw_ui::{Event, Mods, Point, Rect};

use crate::events::{translate_key_event, translate_mods, view_point_to_logical};
use crate::objc::{from_ns_string, sel, send_id_0, Id, NSPoint, NSRange, NSRect, NIL, YES};
use crate::objc_msg::{
    send_bool_0, send_bool_1_sel, send_point_2, send_rect_1_rect, send_rect_2_rect_id, send_u16_0,
    send_u64_0,
};
use crate::text_input::Utf16Range;
use crate::view::view_bounds;
use crate::wipe::WipeString;

/// `KeyPress` is what key admission reads from a key `NSEvent` itself: the physical key code, the
/// modifiers held and whether AppKit sent the event as an auto-repeat. It holds whether or not
/// the key translates to a character.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct KeyPress {
    pub(crate) code: u16,
    pub(crate) mods: Mods,
    pub(crate) is_repeat: bool,
}

/// # Safety
///
/// `event` must be null or a valid key `NSEvent`.
pub(crate) unsafe fn key_press(event: Id) -> Option<KeyPress> {
    if event.is_null() {
        return None;
    }
    // SAFETY: `event` is a valid key `NSEvent`, which answers `keyCode`, `modifierFlags` and
    // `isARepeat`.
    unsafe {
        Some(KeyPress {
            code: send_u16_0(event, sel(c"keyCode")),
            mods: translate_mods(send_u64_0(event, sel(c"modifierFlags"))),
            is_repeat: send_bool_0(event, sel(c"isARepeat")) == YES,
        })
    }
}

/// `NS_EVENT_TYPE_KEY_DOWN` is `NSEventTypeKeyDown`.
const NS_EVENT_TYPE_KEY_DOWN: u64 = 10;

/// # Safety
///
/// `event` must be null or a valid `NSEvent` of any type.
pub(crate) unsafe fn is_key_down_event(event: Id) -> bool {
    // SAFETY: `event` is a valid `NSEvent` by caller contract, and every event answers `type`.
    !event.is_null() && unsafe { send_u64_0(event, sel(c"type")) } == NS_EVENT_TYPE_KEY_DOWN
}

/// # Safety
///
/// `event` must be null or a valid key `NSEvent`.
pub(crate) unsafe fn translate_ns_key(event: Id, down: bool) -> Option<Event> {
    if event.is_null() {
        return None;
    }
    // SAFETY: `event` is a valid key `NSEvent` by caller contract.
    let (code, flags, chars) = unsafe {
        let code = send_u16_0(event, sel(c"keyCode"));
        let flags = send_u64_0(event, sel(c"modifierFlags"));
        let raw_chars = send_id_0(event, sel(c"charactersIgnoringModifiers"));
        (code, flags, from_ns_string(raw_chars).map(WipeString::new))
    };
    translate_key_event(code, chars.as_deref(), flags, down)
}

/// # Safety
///
/// `event` must be null or a valid key `NSEvent`.
pub(crate) unsafe fn event_characters(event: Id) -> Option<WipeString> {
    if event.is_null() {
        return None;
    }
    // SAFETY: `event` is a valid key `NSEvent` responding to `characters`.
    unsafe { from_ns_string(send_id_0(event, sel(c"characters"))).map(WipeString::new) }
}

/// # Safety
///
/// `obj` must be null, an `NSString`, or an `NSAttributedString`.
pub(crate) unsafe fn extract_text_arg(obj: Id) -> Option<String> {
    if obj.is_null() {
        return None;
    }
    // SAFETY: `obj` is an `NSString` or `NSAttributedString` by caller contract.
    unsafe {
        let string_sel = sel(c"string");
        let ns_str = if send_bool_1_sel(obj, sel(c"respondsToSelector:"), string_sel) == YES {
            send_id_0(obj, string_sel)
        } else {
            obj
        };
        from_ns_string(ns_str)
    }
}

pub(crate) fn to_ns_range(range: Utf16Range) -> NSRange {
    NSRange {
        location: range.location,
        length: range.length,
    }
}

/// # Safety
///
/// `view` must be null or a live `OFWView` instance.
pub(crate) unsafe fn view_rect_to_screen(view: Id, rect: Rect) -> NSRect {
    let local = NSRect::new(
        f64::from(rect.x),
        f64::from(rect.y),
        f64::from(rect.w),
        f64::from(rect.h),
    );
    if view.is_null() {
        return local;
    }
    // SAFETY: `view` is a live `OFWView` whose window converts view coordinates to screen space.
    unsafe {
        let in_win = send_rect_2_rect_id(view, sel(c"convertRect:toView:"), local, NIL);
        let win = send_id_0(view, sel(c"window"));
        if win.is_null() {
            return in_win;
        }
        send_rect_1_rect(win, sel(c"convertRectToScreen:"), in_win)
    }
}

/// # Safety
///
/// `view` must be null or a live `OFWView` instance.
pub(crate) unsafe fn screen_point_to_view(view: Id, screen: NSPoint) -> Option<Point> {
    if view.is_null() || !screen.x.is_finite() || !screen.y.is_finite() {
        return None;
    }
    // SAFETY: `view` is a live `OFWView` whose window converts screen rects to window space.
    let (bounds, local) = unsafe {
        let bounds = view_bounds(view);
        let win = send_id_0(view, sel(c"window"));
        let in_win = if win.is_null() {
            screen
        } else {
            let screen_rect = NSRect::new(screen.x, screen.y, 0.0, 0.0);
            send_rect_1_rect(win, sel(c"convertRectFromScreen:"), screen_rect).origin
        };
        let local = send_point_2(view, sel(c"convertPoint:fromView:"), in_win, NIL);
        (bounds, local)
    };
    Some(view_point_to_logical(
        local.x,
        local.y,
        bounds.size.height,
        true,
    ))
}
