//! This module implements the custom AppKit `OFWView` subclass and CoreGraphics presentation.

use std::ffi::{c_void, CStr};
use std::sync::OnceLock;

use ofw_ui::{Cursor, Size};

use crate::cg::{blit_frame, CGContextRef};
use crate::events::cursor_selector_name;
use crate::objc::{
    add_method, catch_panic, class, objc_allocateClassPair, objc_registerClassPair, sel, send_id_0,
    send_void_0, Bool, Class, Id, NSRect, OwnedObj, Sel, ENC_BOOL_0, ENC_BOOL_1, NIL, NO, YES,
};
use crate::objc_msg::{
    send_id_1_rect, send_init_tracking_area, send_rect_0, send_super_void_0, send_void_1_bool,
    send_void_1_id,
};
use crate::{app, text_input_mac, view_input};

/// `NSTrackingMouseMoved | NSTrackingActiveInKeyWindow | NSTrackingInVisibleRect`.
const TRACKING_OPTIONS: usize = 0x02 | 0x20 | 0x200;
const ENC_DRAW_RECT: &CStr = c"v@:{CGRect={CGPoint=dd}{CGSize=dd}}";

static VIEW_CLASS: OnceLock<usize> = OnceLock::new();

/// `create_view` allocates a retained `OFWView` sized to `size` with pointer tracking installed.
pub fn create_view(size: Size) -> OwnedObj {
    let frame = NSRect::new(0.0, 0.0, f64::from(size.w), f64::from(size.h));
    // SAFETY: `OFWView` subclasses `NSView` and accepts `alloc` and `initWithFrame:`.
    let view = unsafe {
        let alloc = send_id_0(view_class(), sel(c"alloc"));
        OwnedObj::from_retained(send_id_1_rect(alloc, sel(c"initWithFrame:"), frame))
    };
    install_tracking_area(view.as_ptr());
    view
}

/// Invariant: `view` is a live `OFWView` instance.
fn install_tracking_area(view: Id) {
    // SAFETY: `NSTrackingArea` accepts `alloc` and `initWithRect:options:owner:userInfo:`,
    // and `NSView` retains the tracking area passed to `addTrackingArea:`.
    unsafe {
        let alloc = send_id_0(class(c"NSTrackingArea"), sel(c"alloc"));
        let area = OwnedObj::from_retained(send_init_tracking_area(
            alloc,
            sel(c"initWithRect:options:owner:userInfo:"),
            NSRect::new(0.0, 0.0, 0.0, 0.0),
            TRACKING_OPTIONS,
            view,
            NIL,
        ));
        send_void_1_id(view, sel(c"addTrackingArea:"), area.as_ptr());
    }
}

/// `view_bounds` reads `view`'s logical bounds rectangle.
///
/// # Safety
///
/// `view` must be null or a live `NSView` instance.
pub unsafe fn view_bounds(view: Id) -> NSRect {
    if view.is_null() {
        return NSRect::default();
    }
    // SAFETY: `view` is a live `NSView` by caller contract.
    unsafe { send_rect_0(view, sel(c"bounds")) }
}

/// `request_redraw` marks `view` dirty so AppKit invokes `drawRect:` on the next display cycle.
///
/// # Safety
///
/// `view` must be null or a live `NSView` instance.
pub unsafe fn request_redraw(view: Id) {
    if !view.is_null() {
        // SAFETY: `view` is a live `NSView` by caller contract.
        unsafe { send_void_1_bool(view, sel(c"setNeedsDisplay:"), YES) };
    }
}

/// `discard_input_context` tells `view`'s `NSTextInputContext` to abandon any marked composition.
///
/// # Safety
///
/// `view` must be null or a live `OFWView` instance.
pub unsafe fn discard_input_context(view: Id) {
    if view.is_null() {
        return;
    }
    // SAFETY: `view` is a live `OFWView` whose `inputContext` accepts `discardMarkedText`.
    unsafe {
        let ctx = send_id_0(view, sel(c"inputContext"));
        if !ctx.is_null() {
            send_void_0(ctx, sel(c"discardMarkedText"));
        }
    }
}

/// `apply_cursor` updates the active AppKit pointer shape to match `cursor`.
pub fn apply_cursor(cursor: Cursor) {
    let selector = match cursor_selector_name(cursor) {
        "arrowCursor" => sel(c"arrowCursor"),
        "pointingHandCursor" => sel(c"pointingHandCursor"),
        "IBeamCursor" => sel(c"IBeamCursor"),
        "resizeLeftRightCursor" => sel(c"resizeLeftRightCursor"),
        "operationNotAllowedCursor" => sel(c"operationNotAllowedCursor"),
        _ => sel(c"arrowCursor"),
    };
    // SAFETY: `NSCursor` responds to every standard cursor factory selector and `set`.
    unsafe {
        let ns_cursor = send_id_0(class(c"NSCursor"), selector);
        if !ns_cursor.is_null() {
            send_void_0(ns_cursor, sel(c"set"));
        }
    }
}

fn view_class() -> Class {
    let raw = *VIEW_CLASS.get_or_init(|| {
        // SAFETY: `NSView` is a valid superclass and `OFWView` is registered once.
        let cls = unsafe { objc_allocateClassPair(class(c"NSView"), c"OFWView".as_ptr(), 0) };
        assert!(!cls.is_null(), "OFWView class pair allocates");
        register_view_methods(cls);
        // SAFETY: `cls` is an un-registered `OFWView` class pair.
        unsafe {
            view_input::register_pointer_methods(cls);
            text_input_mac::register_text_input(cls);
            crate::a11y::register_canvas_methods(cls);
            objc_registerClassPair(cls);
        }
        cls as usize
    });
    raw as Class
}

/// Invariant: `cls` is an un-registered `OFWView` class pair.
fn register_view_methods(cls: Class) {
    let responder = on_accepts_first_responder as *const c_void;
    let first_mouse = on_accepts_first_mouse as *const c_void;
    let backing = on_backing_changed as *const c_void;
    let cursors = on_reset_cursor_rects as *const c_void;
    let methods: &[(&CStr, *const c_void, &CStr)] = &[
        (c"isFlipped", on_is_flipped as *const c_void, ENC_BOOL_0),
        (c"acceptsFirstResponder", responder, ENC_BOOL_0),
        (c"acceptsFirstMouse:", first_mouse, ENC_BOOL_1),
        (c"drawRect:", on_draw_rect as *const c_void, ENC_DRAW_RECT),
        (c"viewDidChangeBackingProperties", backing, c"v@:"),
        (c"resetCursorRects", cursors, c"v@:"),
    ];
    for &(name, imp, types) in methods {
        // SAFETY: `cls` is un-registered and each IMP matches its declared ObjC type encoding.
        assert!(unsafe { add_method(cls, name, imp, types) });
    }
}

extern "C" fn on_is_flipped(_this: Id, _cmd: Sel) -> Bool {
    catch_panic(YES, || YES)
}

extern "C" fn on_accepts_first_responder(_this: Id, _cmd: Sel) -> Bool {
    catch_panic(NO, || YES)
}

extern "C" fn on_accepts_first_mouse(_this: Id, _cmd: Sel, _event: Id) -> Bool {
    catch_panic(NO, || NO)
}

extern "C" fn on_draw_rect(this: Id, _cmd: Sel, _dirty: NSRect) {
    app::catch_app_panic((), || draw_view(this));
}

/// Invariant: `view` is a live `OFWView` inside `drawRect:`.
fn draw_view(view: Id) {
    let Some(frame) = app::render_frame() else {
        return;
    };
    // SAFETY: `view` is a live `OFWView`, and inside `drawRect:` `NSGraphicsContext.currentContext`
    // provides a valid `CGContext` flipped to match `OFWView.isFlipped == YES`.
    unsafe {
        let bounds = view_bounds(view);
        let gfx = send_id_0(class(c"NSGraphicsContext"), sel(c"currentContext"));
        if gfx.is_null() {
            return;
        }
        let cg_ctx: CGContextRef = send_id_0(gfx, sel(c"CGContext"));
        if !blit_frame(cg_ctx, bounds, frame) {
            return;
        }
    }
    crate::a11y::sync_after_frame();
}

extern "C" fn on_backing_changed(this: Id, _cmd: Sel) {
    app::catch_app_panic((), || {
        // SAFETY: `this` is an `OFWView` subclassing `NSView`.
        unsafe {
            send_super_void_0(
                this,
                class(c"NSView"),
                sel(c"viewDidChangeBackingProperties"),
            );
        }
        app::sync_viewport();
    });
}

extern "C" fn on_reset_cursor_rects(_this: Id, _cmd: Sel) {
    app::catch_app_panic((), app::reapply_cursor);
}

#[cfg(test)]
mod tests {
    use crate::objc::AutoreleasePool;
    use crate::objc_msg::send_bool_1_id;

    use super::*;

    #[test]
    fn view_declines_first_mouse_so_activating_clicks_do_not_press_controls() {
        let _pool = AutoreleasePool::new();
        let view = create_view(Size::new(120.0, 80.0));
        // SAFETY: `view` is a live `OFWView` responding to `acceptsFirstMouse:`.
        let accepts = unsafe { send_bool_1_id(view.as_ptr(), sel(c"acceptsFirstMouse:"), NIL) };
        assert_eq!(accepts, NO);
    }

    #[test]
    fn key_down_returns_early_on_nil_event_or_nil_view() {
        let _pool = AutoreleasePool::new();
        let view = create_view(Size::new(120.0, 80.0));
        let dummy = crate::objc::ns_string("k");
        text_input_mac::invoke_key_down_raw(view.as_ptr(), NIL);
        text_input_mac::invoke_key_down_raw(NIL, dummy.as_ptr());
    }
}
