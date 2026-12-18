//! This module defines `OFWMenuTarget`, the target of every menu item the app builds: menu bar
//! commands, standard AppKit actions and context menu items. Each action hands the event AppKit is
//! handling to `app_keys::run_menu_action`, so a key equivalent makes the one tracker call before
//! its command runs, and a mouse choice runs it directly.

use std::ffi::c_void;
use std::mem::transmute;
use std::sync::OnceLock;

use crate::app::{self, catch_app_panic};
use crate::app_keys::{current_event, run_menu_action};
use crate::menu::StandardAction;
use crate::objc::{
    add_method, class, objc_allocateClassPair, objc_msgSend, objc_registerClassPair, sel,
    send_id_0, Bool, Class, Id, OwnedObj, Sel, NIL,
};
use crate::objc_msg::send_isize_0;

static MENU_TARGET_CLASS: OnceLock<usize> = OnceLock::new();

/// `create_menu_target` allocates a retained `OFWMenuTarget` that routes menu choices into `app`.
pub fn create_menu_target() -> OwnedObj {
    let cls = menu_target_class();
    // SAFETY: `OFWMenuTarget` subclasses `NSObject` and accepts `alloc` and `init`.
    unsafe {
        let alloc = send_id_0(cls, sel(c"alloc"));
        OwnedObj::from_retained(send_id_0(alloc, sel(c"init")))
    }
}

/// `menu_target_class` registers `OFWMenuTarget` once. A standard item keeps its AppKit selector,
/// so AppKit still knows the item, and the target answers that selector itself.
fn menu_target_class() -> Class {
    let raw = *MENU_TARGET_CLASS.get_or_init(|| {
        // SAFETY: `NSObject` is a valid superclass and `OFWMenuTarget` registers once.
        let cls =
            unsafe { objc_allocateClassPair(class(c"NSObject"), c"OFWMenuTarget".as_ptr(), 0) };
        assert!(!cls.is_null(), "OFWMenuTarget class pair allocates");
        let standard = StandardAction::ALL
            .map(|action| (action.selector(), on_standard_item_chosen as *const c_void));
        let own = [
            (
                c"menuBarItemChosen:",
                on_menu_bar_item_chosen as *const c_void,
            ),
            (
                c"contextMenuItemChosen:",
                on_context_menu_item_chosen as *const c_void,
            ),
        ];
        for (name, imp) in own.into_iter().chain(standard) {
            // SAFETY: `cls` is un-registered and every IMP matches `void (id, SEL, id)`.
            assert!(unsafe { add_method(cls, name, imp, c"v@:@") });
        }
        // SAFETY: `cls` holds every method and registers once.
        unsafe { objc_registerClassPair(cls) };
        cls as usize
    });
    raw as Class
}

/// Invariant: `sender` is null or a clicked `NSMenuItem` responding to `tag`.
fn sender_tag(sender: Id) -> Option<u32> {
    if sender.is_null() {
        return None;
    }
    // SAFETY: `sender` is the clicked `NSMenuItem` responding to `tag`.
    u32::try_from(unsafe { send_isize_0(sender, sel(c"tag")) }).ok()
}

/// `run_chosen` runs `action` for the event AppKit is handling.
fn run_chosen(action: impl FnOnce()) {
    // SAFETY: AppKit runs menu actions on the main thread, and `current_event` returns nil or the
    // live `NSEvent` AppKit is dispatching.
    unsafe { run_menu_action(current_event(), action) };
}

extern "C" fn on_menu_bar_item_chosen(_this: Id, _cmd: Sel, sender: Id) {
    catch_app_panic((), || {
        if let Some(id) = sender_tag(sender) {
            run_chosen(|| app::handle_menu_bar_command(id));
        }
    });
}

extern "C" fn on_context_menu_item_chosen(_this: Id, _cmd: Sel, sender: Id) {
    catch_app_panic((), || {
        if let Some(id) = sender_tag(sender) {
            run_chosen(|| app::handle_context_menu_command(id));
        }
    });
}

extern "C" fn on_standard_item_chosen(_this: Id, cmd: Sel, sender: Id) {
    catch_app_panic((), || {
        let chosen = StandardAction::ALL
            .into_iter()
            .find(|action| sel(action.selector()) == cmd);
        if let Some(action) = chosen {
            run_chosen(|| forward_standard(action, sender));
        }
    });
}

/// `forward_standard` sends `action`'s selector to `NSApp`, or along the responder chain, where
/// the item's action went before this target answered it.
fn forward_standard(action: StandardAction, sender: Id) {
    // SAFETY: `NSApplication.sharedApplication` returns the live shared application.
    let ns_app = unsafe { send_id_0(class(c"NSApplication"), sel(c"sharedApplication")) };
    let to = if action.targets_app() { ns_app } else { NIL };
    // SAFETY: `ns_app` answers `sendAction:to:from:` with a `BOOL`, `to` is `NSApp` or nil, and
    // `sender` is the chosen `NSMenuItem`.
    unsafe {
        let send: extern "C" fn(Id, Sel, Sel, Id, Id) -> Bool =
            transmute(objc_msgSend as *const ());
        let _ = send(
            ns_app,
            sel(c"sendAction:to:from:"),
            sel(action.selector()),
            to,
            sender,
        );
    }
}
