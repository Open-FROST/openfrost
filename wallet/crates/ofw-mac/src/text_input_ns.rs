//! This module extracts AppKit key, string and geometry values for `NSTextInputClient` callbacks.

use ofw_ui::{Event, Point, Rect};

use crate::events::{translate_key_event, view_point_to_logical};
use crate::objc::{from_ns_string, sel, send_id_0, Id, NSPoint, NSRange, NSRect, NIL, YES};
use crate::objc_msg::{
    send_bool_1_sel, send_point_2, send_rect_1_rect, send_rect_2_rect_id, send_u16_0, send_u64_0,
};
use crate::text_input::Utf16Range;
use crate::view::view_bounds;

pub(crate) fn translate_ns_key(event: Id, down: bool) -> Option<Event> {
    if event.is_null() {
        return None;
    }
    // SAFETY: `event` is a valid key `NSEvent`.
    let (code, flags, chars) = unsafe {
        let code = send_u16_0(event, sel(c"keyCode"));
        let flags = send_u64_0(event, sel(c"modifierFlags"));
        let raw_chars = send_id_0(event, sel(c"charactersIgnoringModifiers"));
        (code, flags, from_ns_string(raw_chars))
    };
    translate_key_event(code, chars.as_deref(), flags, down)
}

pub(crate) fn event_characters(event: Id) -> Option<String> {
    if event.is_null() {
        return None;
    }
    // SAFETY: `event` is a valid key `NSEvent` responding to `characters`.
    unsafe { from_ns_string(send_id_0(event, sel(c"characters"))) }
}

pub(crate) fn extract_text_arg(obj: Id) -> String {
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

pub(crate) fn to_ns_range(range: Utf16Range) -> NSRange {
    NSRange {
        location: range.location,
        length: range.length,
    }
}

pub(crate) fn view_rect_to_screen(view: Id, rect: Rect) -> NSRect {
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
        let win = send_id_0(view, sel(c"window"));
        if win.is_null() {
            return local;
        }
        let in_win = send_rect_2_rect_id(view, sel(c"convertRect:toView:"), local, NIL);
        send_rect_1_rect(win, sel(c"convertRectToScreen:"), in_win)
    }
}

pub(crate) fn screen_point_to_view(view: Id, screen: NSPoint) -> Option<Point> {
    if view.is_null() {
        return None;
    }
    let bounds = view_bounds(view);
    // SAFETY: `view` is a live `OFWView` whose window converts screen rects to window space.
    let local = unsafe {
        let win = send_id_0(view, sel(c"window"));
        let in_win = if win.is_null() {
            screen
        } else {
            let screen_rect = NSRect::new(screen.x, screen.y, 0.0, 0.0);
            send_rect_1_rect(win, sel(c"convertRectFromScreen:"), screen_rect).origin
        };
        send_point_2(view, sel(c"convertPoint:fromView:"), in_win, NIL)
    };
    Some(view_point_to_logical(
        local.x,
        local.y,
        bounds.size.height,
        true,
    ))
}
