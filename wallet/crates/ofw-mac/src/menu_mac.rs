//! This module constructs native AppKit `NSMenu` bars and context menus from [`MacMenuItem`]s.

use std::mem::transmute;

use ofw_ui::Point;

use crate::menu::{default_menu_bar, has_popup_items, MacMenuItem, MenuAction};
use crate::menu_target::create_menu_target;
use crate::objc::{
    class, ns_string, objc_msgSend, sel, send_id_0, AutoreleasePool, Bool, Id, NSPoint, OwnedObj,
    Sel, NIL, NO, YES,
};
use crate::objc_msg::{send_id_1_id, send_void_1_bool, send_void_1_id};

const CONTROL_STATE_OFF: isize = 0;
const CONTROL_STATE_ON: isize = 1;

/// `install_menu_bar` builds the default macOS menu bar and attaches it to `ns_app`.
///
/// # Safety
///
/// `ns_app` must be the live `NSApplication` and `target` must be a live `OFWMenuTarget`.
pub unsafe fn install_menu_bar(ns_app: Id, app_name: &str, target: Id) {
    let items = default_menu_bar(app_name);
    let root = build_ns_menu("", &items, target);
    // SAFETY: `ns_app` retains the menu passed to `setMainMenu:`.
    unsafe { send_void_1_id(ns_app, sel(c"setMainMenu:"), root.as_ptr()) };
    attach_system_submenus(ns_app, root.as_ptr());
}

/// `popup_context_menu` presents `items` as a native AppKit context menu at `at` inside `view`.
///
/// # Safety
///
/// `view` must be null or a live `OFWView` and `target` must be a live `OFWMenuTarget`.
pub unsafe fn popup_context_menu(items: &[MacMenuItem], at: Point, view: Id, target: Id) -> bool {
    if view.is_null() || !at.is_finite() || !has_popup_items(items) {
        return false;
    }
    let _pool = AutoreleasePool::new();
    let menu = build_ns_menu("", items, target);
    let loc = NSPoint {
        x: f64::from(at.x),
        y: f64::from(at.y),
    };
    // AppKit's header says YES means an item was chosen and NO means tracking was cancelled, so
    // this BOOL cannot tell whether the modal menu loop ran.
    // SAFETY: `menu` is a live `NSMenu` and `view` is a live `OFWView` by caller contract.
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
    true
}

/// `choose_item` builds the item for `action` as the menu bar or a context menu does, with a fresh
/// `OFWMenuTarget`, and has `NSApp` send its action to its target from the item, as AppKit does
/// when the user chooses it. Headless hosts use it.
pub(crate) fn choose_item(action: MenuAction) {
    let _pool = AutoreleasePool::new();
    let target = create_menu_target();
    // SAFETY: `NSApplication.sharedApplication` returns the live shared application.
    let ns_app = unsafe { send_id_0(class(c"NSApplication"), sel(c"sharedApplication")) };
    let (action_sel, item_target, tag) = resolve_action(action, target.as_ptr());
    let item = alloc_menu_item("", action_sel, "");
    configure_action_item(item.as_ptr(), tag, 0, true, false, item_target);
    // SAFETY: `ns_app` answers `sendAction:to:from:` with a `BOOL`, `item_target` is the live
    // `target`, and `item` is a live `NSMenuItem`.
    unsafe {
        let send: extern "C" fn(Id, Sel, Sel, Id, Id) -> Bool =
            transmute(objc_msgSend as *const ());
        let _ = send(
            ns_app,
            sel(c"sendAction:to:from:"),
            action_sel,
            item_target,
            item.as_ptr(),
        );
    }
}

/// Invariant: `ns_app` is the live `NSApplication` and `root` is a live `NSMenu`.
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

/// Invariant: `target` is a live `OFWMenuTarget`.
pub(crate) fn build_ns_menu(title: &str, items: &[MacMenuItem], target: Id) -> OwnedObj {
    let ns_title = crate::native_title::NativeTitle::new(title);
    // SAFETY: `NSMenu` responds to `alloc`, `initWithTitle:` and `setAutoenablesItems:`.
    let menu = unsafe {
        let alloc = send_id_0(class(c"NSMenu"), sel(c"alloc"));
        let raw = send_id_1_id(alloc, sel(c"initWithTitle:"), ns_title.visible.as_ptr());
        ns_title.label(raw);
        send_void_1_bool(raw, sel(c"setAutoenablesItems:"), NO);
        OwnedObj::from_retained(raw)
    };
    for entry in items {
        append_menu_item(menu.as_ptr(), entry, target);
    }
    menu
}

/// Invariant: `menu` is a live `NSMenu` and `target` is a live `OFWMenuTarget`.
fn append_menu_item(menu: Id, entry: &MacMenuItem, target: Id) {
    match entry {
        MacMenuItem::Separator => append_separator(menu),
        MacMenuItem::Submenu { title, items } => append_submenu(menu, title, items, target),
        MacMenuItem::Action { .. } => append_action_item(menu, entry, target),
    }
}

/// Invariant: `menu` is a live `NSMenu`.
fn append_separator(menu: Id) {
    // SAFETY: `[NSMenuItem separatorItem]` returns a valid autoreleased separator item.
    unsafe {
        let sep = send_id_0(class(c"NSMenuItem"), sel(c"separatorItem"));
        send_void_1_id(menu, sel(c"addItem:"), sep);
    }
}

/// Invariant: `menu` is a live `NSMenu` and `target` is a live `OFWMenuTarget`.
fn append_submenu(menu: Id, title: &str, items: &[MacMenuItem], target: Id) {
    let holder = alloc_menu_item(title, std::ptr::null(), "");
    let sub = build_ns_menu(title, items, target);
    // SAFETY: `holder` retains `sub` and `menu` retains `holder`.
    unsafe {
        send_void_1_id(holder.as_ptr(), sel(c"setSubmenu:"), sub.as_ptr());
        send_void_1_id(menu, sel(c"addItem:"), holder.as_ptr());
    }
}

/// Invariant: `menu` is a live `NSMenu` and `target` is a live `OFWMenuTarget`.
fn append_action_item(menu: Id, entry: &MacMenuItem, target: Id) {
    let MacMenuItem::Action {
        title,
        key_equivalent,
        modifier_mask,
        enabled,
        checked,
        action,
    } = entry
    else {
        return;
    };
    let (action_sel, item_target, tag) = resolve_action(*action, target);
    let item = alloc_menu_item(title, action_sel, key_equivalent);
    let ptr = item.as_ptr();
    configure_action_item(ptr, tag, *modifier_mask, *enabled, *checked, item_target);
    // Keep one visible Bigger entry while accepting the unshifted US key as well.
    if *action == MenuAction::MenuBar(crate::menu::CMD_BIGGER) && key_equivalent == "=" {
        // SAFETY: Both selectors set BOOL properties on the live NSMenuItem.
        unsafe {
            send_void_1_bool(ptr, sel(c"setHidden:"), YES);
            send_void_1_bool(ptr, sel(c"setAllowsKeyEquivalentWhenHidden:"), YES);
        }
    }
    // SAFETY: `menu` retains `item` when added.
    unsafe { send_void_1_id(menu, sel(c"addItem:"), item.as_ptr()) };
}

fn alloc_menu_item(title: &str, action: Sel, key_eq: &str) -> OwnedObj {
    let ns_title = crate::native_title::NativeTitle::new(title);
    let ns_key = ns_string(key_eq);
    // SAFETY: `NSMenuItem` accepts `alloc` and `initWithTitle:action:keyEquivalent:`.
    unsafe {
        let alloc = send_id_0(class(c"NSMenuItem"), sel(c"alloc"));
        let init: extern "C" fn(Id, Sel, Id, Sel, Id) -> Id = transmute(objc_msgSend as *const ());
        let raw = init(
            alloc,
            sel(c"initWithTitle:action:keyEquivalent:"),
            ns_title.visible.as_ptr(),
            action,
            ns_key.as_ptr(),
        );
        ns_title.label(raw);
        OwnedObj::from_retained(raw)
    }
}

/// Invariant: `item` is a live `NSMenuItem` and `target` is null or a valid ObjC target object.
fn configure_action_item(
    item: Id,
    tag: isize,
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
        set_isize(item, sel(c"setTag:"), tag);
        set_isize(item, sel(c"setState:"), state);
        send_void_1_bool(item, sel(c"setEnabled:"), if enabled { YES } else { NO });
        send_void_1_id(item, sel(c"setTarget:"), target);
    }
}

/// `resolve_action` gives the selector, target and tag of the item for `action`. Every item
/// targets the `OFWMenuTarget`, which passes a key equivalent through key admission first; a
/// standard item keeps its AppKit selector, which the target forwards.
///
/// Invariant: `target` is a live `OFWMenuTarget`.
fn resolve_action(action: MenuAction, target: Id) -> (Sel, Id, isize) {
    match action {
        MenuAction::Standard(standard) => (sel(standard.selector()), target, 0),
        MenuAction::MenuBar(id) => (sel(c"menuBarItemChosen:"), target, id as isize),
        MenuAction::Context(id) => (sel(c"contextMenuItemChosen:"), target, id as isize),
    }
}
