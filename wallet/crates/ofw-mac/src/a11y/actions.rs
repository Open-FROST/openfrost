//! This module implements standard and custom `NSAccessibility` actions on `OFAccessibilityElement`.

use std::ffi::{c_void, CStr};

use ofw_ui::{A11yAction, A11yResult};

use crate::a11y::objc_ext::{create_custom_action, ns_array};
use crate::a11y::runtime::{add_methods, with_live_node};
use crate::app::catch_app_panic;
use crate::app_host::perform_a11y_action;
use crate::objc::{
    catch_panic, from_ns_string, ns_string, sel, send_id_0, Bool, Class, Id, OwnedObj, Sel,
    ENC_BOOL_0, ENC_BOOL_1, NIL, NO, YES,
};

const ACTION_METHODS: &[(&CStr, *const c_void, &CStr)] = &[
    (
        c"accessibilityPerformPress",
        on_press as *const c_void,
        ENC_BOOL_0,
    ),
    (
        c"accessibilityPerformIncrement",
        on_increment as *const c_void,
        ENC_BOOL_0,
    ),
    (
        c"accessibilityPerformDecrement",
        on_decrement as *const c_void,
        ENC_BOOL_0,
    ),
    (
        c"accessibilityPerformShowMenu",
        on_show_menu as *const c_void,
        ENC_BOOL_0,
    ),
    (
        c"accessibilityPerformPick",
        on_pick as *const c_void,
        ENC_BOOL_0,
    ),
    (
        c"accessibilityPerformCancel",
        on_cancel as *const c_void,
        ENC_BOOL_0,
    ),
    (
        c"accessibilityPerformConfirm",
        on_confirm as *const c_void,
        ENC_BOOL_0,
    ),
    (
        c"accessibilityCustomActions",
        on_custom_actions as *const c_void,
        c"@@:",
    ),
    (
        c"ofwPerformCustomAction:",
        on_perform_custom_action as *const c_void,
        ENC_BOOL_1,
    ),
];

/// `register_action_methods` installs action IMPs on `OFAccessibilityElement`.
///
/// # Safety
///
/// `cls` must be an un-registered `OFAccessibilityElement` class pair.
pub(crate) unsafe fn register_action_methods(cls: Class) {
    // SAFETY: Caller guarantees `cls` is un-registered and every IMP matches its encoding.
    unsafe { add_methods(cls, ACTION_METHODS) };
}

fn run_standard_action(this: Id, action: A11yAction) -> Bool {
    catch_app_panic(NO, || {
        let Some(id) = with_live_node(this, |_, _, node| node.id) else {
            return NO;
        };
        if perform_a11y_action(id, action, None) == A11yResult::Handled {
            YES
        } else {
            NO
        }
    })
}

extern "C" fn on_press(this: Id, _cmd: Sel) -> Bool {
    catch_app_panic(NO, || {
        let plan = with_live_node(this, |_, _, node| {
            let action = if node.actions.press {
                Some(A11yAction::Press)
            } else if node.actions.toggle {
                Some(A11yAction::Toggle)
            } else {
                None
            };
            action.map(|a| (node.id, a))
        })
        .flatten();
        let Some((id, action)) = plan else {
            return NO;
        };
        if perform_a11y_action(id, action, None) == A11yResult::Handled {
            YES
        } else {
            NO
        }
    })
}

extern "C" fn on_increment(this: Id, _cmd: Sel) -> Bool {
    run_standard_action(this, A11yAction::Increment)
}

extern "C" fn on_decrement(this: Id, _cmd: Sel) -> Bool {
    run_standard_action(this, A11yAction::Decrement)
}

extern "C" fn on_show_menu(this: Id, _cmd: Sel) -> Bool {
    run_standard_action(this, A11yAction::ShowMenu)
}

extern "C" fn on_pick(this: Id, _cmd: Sel) -> Bool {
    run_standard_action(this, A11yAction::Select)
}

extern "C" fn on_cancel(this: Id, _cmd: Sel) -> Bool {
    run_standard_action(this, A11yAction::Cancel)
}

extern "C" fn on_confirm(this: Id, _cmd: Sel) -> Bool {
    run_standard_action(this, A11yAction::Press)
}

extern "C" fn on_custom_actions(this: Id, _cmd: Sel) -> Id {
    catch_panic(NIL, || {
        let Some(names) = with_live_node(this, |_, _, node| {
            node.actions
                .custom
                .iter()
                .map(|item| item.name.clone())
                .collect::<Vec<_>>()
        }) else {
            return NIL;
        };
        if names.is_empty() {
            return NIL;
        }
        let action_sel = sel(c"ofwPerformCustomAction:");
        let owned: Vec<OwnedObj> = names
            .iter()
            .map(|name| {
                let ns_name = ns_string(name);
                // SAFETY: `ns_name` is a live `NSString` and `this` is the live receiving element.
                unsafe { create_custom_action(ns_name.as_ptr(), this, action_sel) }
            })
            .collect();
        let ptrs: Vec<Id> = owned.iter().map(OwnedObj::as_ptr).collect();
        // SAFETY: Every non-null entry in `ptrs` is kept alive by `owned` during `ns_array`.
        unsafe { ns_array(&ptrs) }
    })
}

extern "C" fn on_perform_custom_action(this: Id, _cmd: Sel, action_obj: Id) -> Bool {
    catch_app_panic(NO, || {
        if action_obj.is_null() {
            return NO;
        }
        // SAFETY: AppKit passes a live `NSAccessibilityCustomAction` responding to `name`.
        let name = unsafe { from_ns_string(send_id_0(action_obj, sel(c"name"))) };
        let Some(name) = name else {
            return NO;
        };
        let target = with_live_node(this, |_, _, node| {
            node.actions
                .custom
                .iter()
                .find(|item| item.name == name)
                .map(|item| (node.id, item.id.clone()))
        })
        .flatten();
        let Some((id, action_id)) = target else {
            return NO;
        };
        if perform_a11y_action(id, A11yAction::Custom(action_id), None) == A11yResult::Handled {
            YES
        } else {
            NO
        }
    })
}
