//! This module creates the native macOS `NSWindow` and handles window delegate notifications.

use std::ffi::c_void;
use std::sync::OnceLock;

use ofw_ui::{Event, Size};

use crate::app::{self, catch_app_panic};
use crate::events::sanitize_min_window_size;
use crate::objc::{
    add_method, class, ns_string, objc_allocateClassPair, objc_registerClassPair, sel, send_id_0,
    send_void_0, Class, Id, NSRect, NSSize, OwnedObj, NO, YES,
};
use crate::objc_msg::{
    send_bool_1_id, send_f64_0, send_init_window, send_void_1_bool, send_void_1_id,
    send_void_1_size,
};

const WINDOW_STYLE_TITLED: usize = 1 << 0;
const WINDOW_STYLE_CLOSABLE: usize = 1 << 1;
const WINDOW_STYLE_MINIATURIZABLE: usize = 1 << 2;
const WINDOW_STYLE_RESIZABLE: usize = 1 << 3;
const WINDOW_STYLE_STANDARD: usize = WINDOW_STYLE_TITLED
    | WINDOW_STYLE_CLOSABLE
    | WINDOW_STYLE_MINIATURIZABLE
    | WINDOW_STYLE_RESIZABLE;
const BACKING_STORE_BUFFERED: usize = 2;

static WINDOW_DELEGATE_CLASS: OnceLock<usize> = OnceLock::new();

/// `create_window_delegate` allocates a retained `OFWWindowDelegate` instance.
pub fn create_window_delegate() -> OwnedObj {
    let cls = window_delegate_class();
    // SAFETY: `cls` is a registered subclass of `NSObject` accepting `alloc` and `init`.
    unsafe {
        let alloc = send_id_0(cls, sel(c"alloc"));
        OwnedObj::from_retained(send_id_0(alloc, sel(c"init")))
    }
}

/// `create_window` builds a resizable AppKit `NSWindow` hosting `view` and `delegate`.
///
/// # Safety
///
/// `view` must be a live `OFWView` and `delegate` must be a live `OFWWindowDelegate`.
pub unsafe fn create_window(
    title: &str,
    size: Size,
    min_size: Size,
    view: Id,
    delegate: Id,
) -> OwnedObj {
    let frame = NSRect::new(0.0, 0.0, f64::from(size.w), f64::from(size.h));
    let min_ns = ns_min_size(min_size);
    let ns_title = ns_string(title);
    // SAFETY: `NSWindow` responds to allocation, initialization and standard configuration calls.
    unsafe {
        let alloc = send_id_0(class(c"NSWindow"), sel(c"alloc"));
        let raw = send_init_window(
            alloc,
            sel(c"initWithContentRect:styleMask:backing:defer:"),
            frame,
            WINDOW_STYLE_STANDARD,
            BACKING_STORE_BUFFERED,
            NO,
        );
        let window = OwnedObj::from_retained(raw);
        configure_window(window.as_ptr(), ns_title.as_ptr(), min_ns, view, delegate);
        window
    }
}

fn ns_min_size(min_size: Size) -> NSSize {
    let clean = sanitize_min_window_size(min_size);
    NSSize {
        width: f64::from(clean.w),
        height: f64::from(clean.h),
    }
}

/// # Safety
///
/// `window`, `title`, `view` and `delegate` must be valid AppKit objects.
unsafe fn configure_window(window: Id, title: Id, min_size: NSSize, view: Id, delegate: Id) {
    // SAFETY: All selectors are standard `NSWindow` configuration methods with matching signatures.
    unsafe {
        send_void_1_bool(window, sel(c"setReleasedWhenClosed:"), NO);
        send_void_1_id(window, sel(c"setTitle:"), title);
        send_void_1_size(window, sel(c"setContentMinSize:"), min_size);
        send_void_1_bool(window, sel(c"setAcceptsMouseMovedEvents:"), YES);
        send_void_1_id(window, sel(c"setContentView:"), view);
        send_void_1_id(window, sel(c"setDelegate:"), delegate);
        let _ = send_bool_1_id(window, sel(c"makeFirstResponder:"), view);
        send_void_0(window, sel(c"center"));
    }
}

/// `backing_scale_factor` reads the window's active display scale factor.
///
/// # Safety
///
/// `window` must be null or a live `NSWindow` instance.
pub unsafe fn backing_scale_factor(window: Id) -> f64 {
    if window.is_null() {
        return 1.0;
    }
    // SAFETY: `window` is a live `NSWindow` by caller contract.
    unsafe { send_f64_0(window, sel(c"backingScaleFactor")) }
}

/// `order_front` displays and focuses `window`.
///
/// # Safety
///
/// `window` must be null or a live `NSWindow` instance.
pub unsafe fn order_front(window: Id) {
    if !window.is_null() {
        // SAFETY: `window` is a live `NSWindow` by caller contract.
        unsafe { send_void_1_id(window, sel(c"makeKeyAndOrderFront:"), crate::objc::NIL) };
    }
}

fn window_delegate_class() -> Class {
    let raw = *WINDOW_DELEGATE_CLASS.get_or_init(|| {
        // SAFETY: `NSObject` is a valid superclass and this class name is registered once.
        let cls =
            unsafe { objc_allocateClassPair(class(c"NSObject"), c"OFWWindowDelegate".as_ptr(), 0) };
        assert!(!cls.is_null(), "OFWWindowDelegate class pair allocates");
        register_delegate_methods(cls);
        // SAFETY: All delegate methods have been added before registering the class pair.
        unsafe { objc_registerClassPair(cls) };
        cls as usize
    });
    raw as Class
}

/// Invariant: `cls` is an un-registered `OFWWindowDelegate` class pair.
fn register_delegate_methods(cls: Class) {
    let methods: &[(&std::ffi::CStr, *const c_void)] = &[
        (c"windowDidResize:", on_window_did_resize as *const c_void),
        (
            c"windowDidChangeBackingProperties:",
            on_window_did_change_backing as *const c_void,
        ),
        (
            c"windowDidBecomeKey:",
            on_window_did_become_key as *const c_void,
        ),
        (
            c"windowDidResignKey:",
            on_window_did_resign_key as *const c_void,
        ),
        (c"windowWillClose:", on_window_will_close as *const c_void),
    ];
    for &(name, imp) in methods {
        // SAFETY: `cls` is un-registered and each IMP matches `void (id, SEL, id)`.
        let ok = unsafe { add_method(cls, name, imp, c"v@:@") };
        assert!(ok, "OFWWindowDelegate method registers");
    }
}

extern "C" fn on_window_did_resize(_this: Id, _cmd: crate::objc::Sel, _notif: Id) {
    catch_app_panic((), app::sync_viewport);
}

extern "C" fn on_window_did_change_backing(_this: Id, _cmd: crate::objc::Sel, _notif: Id) {
    catch_app_panic((), app::sync_viewport);
}

extern "C" fn on_window_did_become_key(_this: Id, _cmd: crate::objc::Sel, _notif: Id) {
    catch_app_panic((), || {
        app::set_window_key(true);
        let _ = app::dispatch_event(Event::FocusWindow(true));
    });
}

extern "C" fn on_window_did_resign_key(_this: Id, _cmd: crate::objc::Sel, _notif: Id) {
    catch_app_panic((), || {
        app::set_window_key(false);
        app::discard_active_composition();
        let _ = app::dispatch_event(Event::FocusWindow(false));
    });
}

extern "C" fn on_window_will_close(_this: Id, _cmd: crate::objc::Sel, _notif: Id) {
    catch_app_panic((), app::mark_window_closed);
}
