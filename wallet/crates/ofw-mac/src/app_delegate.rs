//! This module registers `OFWAppDelegate` for macOS `NSApplication` lifecycle notifications.

use std::ffi::{c_void, CStr};
use std::sync::OnceLock;

use crate::app::{self, activate_app, active_handles};
use crate::objc::{
    add_method, catch_panic, class, objc_allocateClassPair, objc_registerClassPair, sel, send_id_0,
    Bool, Class, Id, OwnedObj, Sel, ENC_BOOL_1, YES,
};
use crate::window;

static APP_DELEGATE_CLASS: OnceLock<usize> = OnceLock::new();

pub(crate) fn create_app_delegate() -> OwnedObj {
    // SAFETY: `OFWAppDelegate` subclasses `NSObject` and responds to `alloc` and `init`.
    unsafe {
        let alloc = send_id_0(app_delegate_class(), sel(c"alloc"));
        OwnedObj::from_retained(send_id_0(alloc, sel(c"init")))
    }
}

fn app_delegate_class() -> Class {
    let raw = *APP_DELEGATE_CLASS.get_or_init(|| {
        // SAFETY: `NSObject` is a valid superclass and `OFWAppDelegate` registers once.
        let cls =
            unsafe { objc_allocateClassPair(class(c"NSObject"), c"OFWAppDelegate".as_ptr(), 0) };
        assert!(!cls.is_null(), "OFWAppDelegate class pair allocates");
        register_delegate_methods(cls);
        // SAFETY: All `OFWAppDelegate` methods are added before finalizing the class pair.
        unsafe { objc_registerClassPair(cls) };
        cls as usize
    });
    raw as Class
}

fn register_delegate_methods(cls: Class) {
    let notif_methods: &[(&CStr, *const c_void)] = &[
        (
            c"applicationDidFinishLaunching:",
            on_did_finish_launching as *const c_void,
        ),
        (
            c"applicationDidBecomeActive:",
            on_did_become_active as *const c_void,
        ),
        (
            c"applicationDidResignActive:",
            on_did_resign_active as *const c_void,
        ),
        (
            c"applicationWillTerminate:",
            on_will_terminate as *const c_void,
        ),
    ];
    // SAFETY: `cls` is un-registered and each IMP matches its declared ObjC type encoding.
    unsafe {
        for &(name, imp) in notif_methods {
            assert!(add_method(cls, name, imp, c"v@:@"));
        }
        assert!(add_method(
            cls,
            c"applicationShouldTerminateAfterLastWindowClosed:",
            on_should_terminate_after_last_window_closed as *const c_void,
            ENC_BOOL_1,
        ));
    }
}

extern "C" fn on_did_finish_launching(_this: Id, _cmd: Sel, _notif: Id) {
    catch_panic((), || {
        // SAFETY: `NSApplication.sharedApplication` returns the live main application.
        let ns_app = unsafe { send_id_0(class(c"NSApplication"), sel(c"sharedApplication")) };
        if let Some((_, win)) = active_handles() {
            window::order_front(win);
        }
        activate_app(ns_app);
    });
}

extern "C" fn on_did_become_active(_this: Id, _cmd: Sel, _notif: Id) {
    catch_panic((), || app::set_app_active(true));
}

extern "C" fn on_did_resign_active(_this: Id, _cmd: Sel, _notif: Id) {
    catch_panic((), || app::set_app_active(false));
}

extern "C" fn on_will_terminate(_this: Id, _cmd: Sel, _notif: Id) {
    catch_panic((), app::mark_window_closed);
}

extern "C" fn on_should_terminate_after_last_window_closed(
    _this: Id,
    _cmd: Sel,
    _sender: Id,
) -> Bool {
    YES
}
