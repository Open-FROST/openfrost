//! This module implements macOS pointer and scroll wheel IMP callbacks for `OFWView`.

use std::ffi::{c_void, CStr};

use ofw_ui::{Event, MouseButton, Point};

use crate::app::{self, catch_app_panic};
use crate::events::{
    clamp_click_count, translate_mods, translate_mouse_button, translate_other_mouse_drag,
    translate_scroll_deltas, view_point_to_logical,
};
use crate::objc::{add_method, sel, Class, Id, Sel, NIL, YES};
use crate::objc_msg::{
    send_bool_0, send_f64_0, send_isize_0, send_point_0, send_point_2, send_u64_0,
};
use crate::view::view_bounds;

/// `register_pointer_methods` attaches mouse and scroll wheel IMPs to `OFWView`.
///
/// # Safety
///
/// `cls` must be an un-registered `OFWView` class pair.
pub unsafe fn register_pointer_methods(cls: Class) {
    let methods: &[(&CStr, *const c_void)] = &[
        (c"mouseDown:", on_left_down as *const c_void),
        (c"mouseUp:", on_left_up as *const c_void),
        (c"rightMouseDown:", on_right_down as *const c_void),
        (c"rightMouseUp:", on_right_up as *const c_void),
        (c"otherMouseDown:", on_other_down as *const c_void),
        (c"otherMouseUp:", on_other_up as *const c_void),
        (c"mouseMoved:", on_mouse_move as *const c_void),
        (c"mouseDragged:", on_mouse_move as *const c_void),
        (c"rightMouseDragged:", on_mouse_move as *const c_void),
        (c"otherMouseDragged:", on_other_drag as *const c_void),
        (c"scrollWheel:", on_scroll_wheel as *const c_void),
    ];
    for &(name, imp) in methods {
        // SAFETY: `cls` is un-registered by caller contract and each IMP matches `void (id, SEL, id)`.
        let ok = unsafe { add_method(cls, name, imp, c"v@:@") };
        assert!(ok, "OFWView pointer method registers");
    }
}

/// Invariant: `view` is a live `OFWView` and `event` is a valid mouse or scroll `NSEvent`.
fn event_point(view: Id, event: Id) -> Point {
    // SAFETY: `event` is a valid `NSEvent` and `view` is a live `OFWView`.
    let (bounds, local) = unsafe {
        let bounds = view_bounds(view);
        let loc = send_point_0(event, sel(c"locationInWindow"));
        let local = send_point_2(view, sel(c"convertPoint:fromView:"), loc, NIL);
        (bounds, local)
    };
    view_point_to_logical(local.x, local.y, bounds.size.height, true)
}

/// Invariant: `event` is a valid `NSEvent`.
fn event_mods(event: Id) -> ofw_ui::Mods {
    // SAFETY: `event` is a valid `NSEvent` responding to `modifierFlags`.
    let flags = unsafe { send_u64_0(event, sel(c"modifierFlags")) };
    translate_mods(flags)
}

/// Invariant: `view` is a live `OFWView` and `event` is a valid mouse `NSEvent`.
fn dispatch_mouse_down(view: Id, event: Id, button: MouseButton) {
    // SAFETY: `event` is a valid mouse `NSEvent` responding to `clickCount`.
    let clicks = clamp_click_count(unsafe { send_isize_0(event, sel(c"clickCount")) });
    let _ = app::dispatch_event(Event::MouseDown {
        at: event_point(view, event),
        button,
        mods: event_mods(event),
        clicks,
    });
}

/// Invariant: `view` is a live `OFWView` and `event` is a valid mouse `NSEvent`.
fn dispatch_mouse_up(view: Id, event: Id, button: MouseButton) {
    let _ = app::dispatch_event(Event::MouseUp {
        at: event_point(view, event),
        button,
        mods: event_mods(event),
    });
}

/// Invariant: `event` is a valid mouse `NSEvent`.
fn other_button_number(event: Id) -> isize {
    // SAFETY: `event` is a valid mouse `NSEvent` responding to `buttonNumber`.
    unsafe { send_isize_0(event, sel(c"buttonNumber")) }
}

/// Invariant: `event` is a valid mouse `NSEvent`.
fn other_button(event: Id) -> Option<MouseButton> {
    translate_mouse_button(other_button_number(event))
}

extern "C" fn on_left_down(this: Id, _cmd: Sel, event: Id) {
    catch_app_panic((), || dispatch_mouse_down(this, event, MouseButton::Left));
}

extern "C" fn on_left_up(this: Id, _cmd: Sel, event: Id) {
    catch_app_panic((), || dispatch_mouse_up(this, event, MouseButton::Left));
}

extern "C" fn on_right_down(this: Id, _cmd: Sel, event: Id) {
    catch_app_panic((), || dispatch_mouse_down(this, event, MouseButton::Right));
}

extern "C" fn on_right_up(this: Id, _cmd: Sel, event: Id) {
    catch_app_panic((), || dispatch_mouse_up(this, event, MouseButton::Right));
}

extern "C" fn on_other_down(this: Id, _cmd: Sel, event: Id) {
    catch_app_panic((), || {
        if let Some(button) = other_button(event) {
            dispatch_mouse_down(this, event, button);
        }
    });
}

extern "C" fn on_other_up(this: Id, _cmd: Sel, event: Id) {
    catch_app_panic((), || {
        if let Some(button) = other_button(event) {
            dispatch_mouse_up(this, event, button);
        }
    });
}

extern "C" fn on_mouse_move(this: Id, _cmd: Sel, event: Id) {
    catch_app_panic((), || {
        let _ = app::dispatch_event(Event::MouseMove {
            at: event_point(this, event),
            mods: event_mods(event),
        });
    });
}

extern "C" fn on_other_drag(this: Id, _cmd: Sel, event: Id) {
    catch_app_panic((), || {
        let number = other_button_number(event);
        if let Some(ev) =
            translate_other_mouse_drag(number, event_point(this, event), event_mods(event))
        {
            let _ = app::dispatch_event(ev);
        }
    });
}

extern "C" fn on_scroll_wheel(this: Id, _cmd: Sel, event: Id) {
    catch_app_panic((), || {
        // SAFETY: `event` is a valid scroll `NSEvent` exposing precise and scrolling deltas.
        let (dx_raw, dy_raw, precise) = unsafe {
            let precise = send_bool_0(event, sel(c"hasPreciseScrollingDeltas")) == YES;
            let dx = send_f64_0(event, sel(c"scrollingDeltaX"));
            let dy = send_f64_0(event, sel(c"scrollingDeltaY"));
            (dx, dy, precise)
        };
        let (dx, dy) = translate_scroll_deltas(dx_raw, dy_raw, precise);
        let _ = app::dispatch_event(Event::Scroll {
            dx,
            dy,
            at: event_point(this, event),
        });
    });
}
