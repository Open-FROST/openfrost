//! Observe display changes on NSWorkspace's own notification center.
use std::mem::transmute;

use crate::app::{catch_app_panic, try_with_state};
use crate::objc::{catch_panic, class, objc_msgSend, sel, send_id_0, Bool, Id, Sel, NIL, NO, YES};
use crate::objc_msg::send_bool_0;

#[link(name = "AppKit", kind = "framework")]
extern "C" {
    static NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification: Id;
}

fn workspace() -> Id {
    // SAFETY: AppKit supplies a shared NSWorkspace instance on the main thread.
    unsafe { send_id_0(class(c"NSWorkspace"), sel(c"sharedWorkspace")) }
}

fn delegate() -> Option<Id> {
    try_with_state(|s| s.window_open.then_some(s.app_delegate_ptr()))
        .flatten()
        .filter(|p| !p.is_null())
}

pub(crate) fn observe_motion() {
    let Some(observer) = delegate() else { return };
    let ws = workspace();
    // SAFETY: The workspace owns the center. The live OFWAppDelegate responds to
    // ofwDisplayOptionsChanged: with void (id, SEL, id) until unregistered on close.
    unsafe {
        let center = send_id_0(ws, sel(c"notificationCenter"));
        let add: extern "C" fn(Id, Sel, Id, Sel, Id, Id) = transmute(objc_msgSend as *const ());
        add(
            center,
            sel(c"addObserver:selector:name:object:"),
            observer,
            sel(c"ofwDisplayOptionsChanged:"),
            NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification,
            ws,
        );
    }
    refresh();
}

pub(crate) fn stop_observing() {
    let Some(observer) = delegate() else { return };
    let ws = workspace();
    // SAFETY: The center accepts the same retained delegate, name and workspace as registration.
    unsafe {
        let center = send_id_0(ws, sel(c"notificationCenter"));
        let remove: extern "C" fn(Id, Sel, Id, Id, Id) = transmute(objc_msgSend as *const ());
        remove(
            center,
            sel(c"removeObserver:name:object:"),
            observer,
            NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification,
            ws,
        );
    }
}

fn refresh() {
    // SAFETY: The main-thread shared workspace returns a BOOL for this display preference.
    let reduced =
        unsafe { send_bool_0(workspace(), sel(c"accessibilityDisplayShouldReduceMotion")) == YES };
    crate::preferences::update_theme(|theme| theme.with_reduced_motion(reduced));
}

pub(crate) extern "C" fn on_change(this: Id, _: Sel, _: Id) {
    catch_panic((), || {
        if crate::app_state::is_main_thread()
            && crate::app::try_with_state_mut(|s| s.app_delegate_ptr()) == Some(this)
        {
            on_refresh(this, sel(c"ofwRefreshMotion:"), NIL);
            return;
        }
        // SAFETY: The notification receiver is the live delegate. NSObject queues its
        // single-object selector on the main thread and retains the receiver until delivery.
        unsafe {
            let enqueue: extern "C" fn(Id, Sel, Sel, Id, Bool) =
                transmute(objc_msgSend as *const ());
            enqueue(
                this,
                sel(c"performSelectorOnMainThread:withObject:waitUntilDone:"),
                sel(c"ofwRefreshMotion:"),
                NIL,
                NO,
            );
        }
    });
}

pub(crate) extern "C" fn on_refresh(this: Id, _: Sel, _: Id) {
    catch_app_panic((), || {
        if delegate() == Some(this) {
            refresh();
        }
    });
}
