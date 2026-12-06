//! This module constructs native AppKit `NSMenu` bars and context menus from [`MacMenuItem`]s.

use std::ffi::c_void;
use std::mem::transmute;
use std::sync::OnceLock;

use ofw_ui::{MenuSpec, Point};

use crate::app;
use crate::menu::{default_menu_bar, translate_menu_spec, MacMenuItem, StandardAction};
use crate::objc::{
    add_method, catch_panic, class, ns_string, objc_allocateClassPair, objc_msgSend,
    objc_registerClassPair, sel, send_id_0, AutoreleasePool, Bool, Class, Id, NSPoint, OwnedObj,
    Sel, NIL, NO, YES,
};
use crate::objc_msg::{send_id_1_id, send_isize_0, send_void_1_bool, send_void_1_id};

const CONTROL_STATE_OFF: isize = 0;
const CONTROL_STATE_ON: isize = 1;

static MENU_TARGET_CLASS: OnceLock<usize> = OnceLock::new();

/// `create_menu_target` allocates a retained `OFWMenuTarget` that routes menu clicks into `app`.
pub fn create_menu_target() -> OwnedObj {
    let cls = menu_target_class();
    // SAFETY: `OFWMenuTarget` subclasses `NSObject` and accepts `alloc` and `init`.
    unsafe {
        let alloc = send_id_0(cls, sel(c"alloc"));
        OwnedObj::from_retained(send_id_0(alloc, sel(c"init")))
    }
}

/// `install_menu_bar` builds the default macOS menu bar from `MenuSpec` and attaches it to `ns_app`.
pub fn install_menu_bar(ns_app: Id, app_name: &str, target: Id) {
    let spec = default_menu_bar(app_name);
    let items = translate_menu_spec(&spec);
    let root = build_ns_menu("", &items, ns_app, target);
    // SAFETY: `ns_app` retains the menu passed to `setMainMenu:`.
    unsafe { send_void_1_id(ns_app, sel(c"setMainMenu:"), root.as_ptr()) };
    attach_system_submenus(ns_app, root.as_ptr());
}

/// `popup_context_menu` presents `spec` as a native AppKit context menu at `at` inside `view`.
pub fn popup_context_menu(spec: &MenuSpec, at: Point, view: Id, target: Id) {
    if view.is_null() {
        return;
    }
    let _pool = AutoreleasePool::new();
    let items = translate_menu_spec(spec);
    // SAFETY: `NSApplication.sharedApplication` returns the live shared application.
    let ns_app = unsafe { send_id_0(class(c"NSApplication"), sel(c"sharedApplication")) };
    let menu = build_ns_menu("", &items, ns_app, target);
    let loc = NSPoint {
        x: f64::from(at.x),
        y: f64::from(at.y),
    };
    // SAFETY: `menu` is a live `NSMenu` and `view` is a live `OFWView`.
    unsafe {
        let popup: extern "C" fn(Id, Sel, Id, NSPoint, Id) -> Bool =
            transmute(objc_msgSend as *const ());
        let _ = popup(
            menu.as_ptr(),
            sel(c"popUpMenuPositioningItem:atLocation:inView:"),
            NIL,
            loc,
            view,
        );
    }
}

fn attach_system_submenus(ns_app: Id, root: Id) {
    for (title, setter) in [
        ("Window", sel(c"setWindowsMenu:")),
        ("Help", sel(c"setHelpMenu:")),
    ] {
        let ns_title = ns_string(title);
        // SAFETY: `root` is a valid `NSMenu` and `ns_app` accepts `setWindowsMenu:`/`setHelpMenu:`.
        unsafe {
            let item = send_id_1_id(root, sel(c"itemWithTitle:"), ns_title.as_ptr());
            if !item.is_null() {
                let sub = send_id_0(item, sel(c"submenu"));
                if !sub.is_null() {
                    send_void_1_id(ns_app, setter, sub);
                }
            }
        }
    }
}

fn build_ns_menu(title: &str, items: &[MacMenuItem], ns_app: Id, target: Id) -> OwnedObj {
    let ns_title = ns_string(title);
    // SAFETY: `NSMenu` responds to `alloc`, `initWithTitle:` and `setAutoenablesItems:`.
    let menu = unsafe {
        let alloc = send_id_0(class(c"NSMenu"), sel(c"alloc"));
        let raw = send_id_1_id(alloc, sel(c"initWithTitle:"), ns_title.as_ptr());
        send_void_1_bool(raw, sel(c"setAutoenablesItems:"), NO);
        OwnedObj::from_retained(raw)
    };
    for entry in items {
        append_menu_item(menu.as_ptr(), entry, ns_app, target);
    }
    menu
}

fn append_menu_item(menu: Id, entry: &MacMenuItem, ns_app: Id, target: Id) {
    match entry {
        MacMenuItem::Separator => append_separator(menu),
        MacMenuItem::Submenu { title, items } => append_submenu(menu, title, items, ns_app, target),
        MacMenuItem::Action { .. } => append_action_item(menu, entry, ns_app, target),
    }
}

fn append_separator(menu: Id) {
    // SAFETY: `[NSMenuItem separatorItem]` returns a valid autoreleased separator item.
    unsafe {
        let sep = send_id_0(class(c"NSMenuItem"), sel(c"separatorItem"));
        send_void_1_id(menu, sel(c"addItem:"), sep);
    }
}

fn append_submenu(menu: Id, title: &str, items: &[MacMenuItem], ns_app: Id, target: Id) {
    let holder = alloc_menu_item(title, std::ptr::null(), "");
    let sub = build_ns_menu(title, items, ns_app, target);
    // SAFETY: `holder` retains `sub` and `menu` retains `holder`.
    unsafe {
        send_void_1_id(holder.as_ptr(), sel(c"setSubmenu:"), sub.as_ptr());
        send_void_1_id(menu, sel(c"addItem:"), holder.as_ptr());
    }
}

fn append_action_item(menu: Id, entry: &MacMenuItem, ns_app: Id, target: Id) {
    let MacMenuItem::Action {
        id,
        title,
        key_equivalent,
        modifier_mask,
        enabled,
        checked,
        standard,
    } = entry
    else {
        return;
    };
    let (action_sel, item_target) = resolve_action(*standard, ns_app, target);
    let item = alloc_menu_item(title, action_sel, key_equivalent);
    configure_action_item(
        item.as_ptr(),
        *id,
        *modifier_mask,
        *enabled,
        *checked,
        item_target,
    );
    // SAFETY: `menu` retains `item` when added.
    unsafe { send_void_1_id(menu, sel(c"addItem:"), item.as_ptr()) };
}

fn alloc_menu_item(title: &str, action: Sel, key_eq: &str) -> OwnedObj {
    let ns_title = ns_string(title);
    let ns_key = ns_string(key_eq);
    // SAFETY: `NSMenuItem` accepts `alloc` and `initWithTitle:action:keyEquivalent:`.
    unsafe {
        let alloc = send_id_0(class(c"NSMenuItem"), sel(c"alloc"));
        let init: extern "C" fn(Id, Sel, Id, Sel, Id) -> Id = transmute(objc_msgSend as *const ());
        let raw = init(
            alloc,
            sel(c"initWithTitle:action:keyEquivalent:"),
            ns_title.as_ptr(),
            action,
            ns_key.as_ptr(),
        );
        OwnedObj::from_retained(raw)
    }
}

fn configure_action_item(
    item: Id,
    id: u32,
    modifier_mask: u64,
    enabled: bool,
    checked: bool,
    target: Id,
) {
    let state = if checked {
        CONTROL_STATE_ON
    } else {
        CONTROL_STATE_OFF
    };
    // SAFETY: `item` is a live `NSMenuItem` accepting all standard configuration selectors.
    unsafe {
        let set_mask: extern "C" fn(Id, Sel, u64) = transmute(objc_msgSend as *const ());
        let set_isize: extern "C" fn(Id, Sel, isize) = transmute(objc_msgSend as *const ());
        set_mask(item, sel(c"setKeyEquivalentModifierMask:"), modifier_mask);
        set_isize(item, sel(c"setTag:"), id as isize);
        set_isize(item, sel(c"setState:"), state);
        send_void_1_bool(item, sel(c"setEnabled:"), if enabled { YES } else { NO });
        send_void_1_id(item, sel(c"setTarget:"), target);
    }
}

fn resolve_action(standard: Option<StandardAction>, ns_app: Id, target: Id) -> (Sel, Id) {
    match standard {
        Some(StandardAction::About) => (sel(c"orderFrontStandardAboutPanel:"), ns_app),
        Some(StandardAction::Hide) => (sel(c"hide:"), ns_app),
        Some(StandardAction::HideOthers) => (sel(c"hideOtherApplications:"), ns_app),
        Some(StandardAction::ShowAll) => (sel(c"unhideAllApplications:"), ns_app),
        Some(StandardAction::Quit) => (sel(c"terminate:"), ns_app),
        Some(StandardAction::CloseWindow) => (sel(c"performClose:"), NIL),
        Some(StandardAction::FullScreen) => (sel(c"toggleFullScreen:"), NIL),
        Some(StandardAction::Minimize) => (sel(c"performMiniaturize:"), NIL),
        Some(StandardAction::Zoom) => (sel(c"performZoom:"), NIL),
        None => (sel(c"menuItemChosen:"), target),
    }
}

fn menu_target_class() -> Class {
    let raw = *MENU_TARGET_CLASS.get_or_init(|| {
        // SAFETY: `NSObject` is a valid superclass and `OFWMenuTarget` registers once.
        let cls =
            unsafe { objc_allocateClassPair(class(c"NSObject"), c"OFWMenuTarget".as_ptr(), 0) };
        assert!(!cls.is_null(), "OFWMenuTarget class pair allocates");
        // SAFETY: `cls` is un-registered and `on_menu_item_chosen` matches `void (id, SEL, id)`.
        unsafe {
            assert!(add_method(
                cls,
                c"menuItemChosen:",
                on_menu_item_chosen as *const c_void,
                c"v@:@",
            ));
            objc_registerClassPair(cls);
        }
        cls as usize
    });
    raw as Class
}

extern "C" fn on_menu_item_chosen(_this: Id, _cmd: Sel, sender: Id) {
    catch_panic((), || {
        if sender.is_null() {
            return;
        }
        // SAFETY: `sender` is the clicked `NSMenuItem` responding to `tag`.
        let tag = unsafe { send_isize_0(sender, sel(c"tag")) };
        if let Ok(id) = u32::try_from(tag) {
            app::handle_menu_command(id);
        }
    });
}
