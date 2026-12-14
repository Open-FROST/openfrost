//! This module implements state, focus, hierarchy and frame selectors on `OFAccessibilityElement`.

use std::ffi::{c_void, CStr};

use ofw_ui::{A11yAction, Role, States};

use crate::a11y::notify;
use crate::a11y::objc_ext::{ns_array, retain_autorelease, ENC_FRAME, ENC_VOID_BOOL};
use crate::a11y::runtime::{
    add_methods, child_element_ptrs, element_ptr_for, retained_view_handle, with_live_node,
};
use crate::a11y::tree::{effective_focus, in_modal_scope, EffectiveTree};
use crate::a11y::value::is_child_selected;
use crate::app::{catch_app_panic, try_with_state};
use crate::app_host::perform_a11y_action;
use crate::objc::{
    catch_panic, sel, send_id_0, Bool, Class, Id, NSRect, Sel, ENC_BOOL_0, NIL, NO, YES,
};
use crate::text_input_ns::view_rect_to_screen;

const STATE_METHODS: &[(&CStr, *const c_void, &CStr)] = &[
    (
        c"isAccessibilityEnabled",
        on_enabled as *const c_void,
        ENC_BOOL_0,
    ),
    (
        c"isAccessibilityFocused",
        on_focused as *const c_void,
        ENC_BOOL_0,
    ),
    (
        c"setAccessibilityFocused:",
        on_set_focused as *const c_void,
        ENC_VOID_BOOL,
    ),
    (
        c"isAccessibilityRequired",
        on_required as *const c_void,
        ENC_BOOL_0,
    ),
    (
        c"isAccessibilityExpanded",
        on_expanded as *const c_void,
        ENC_BOOL_0,
    ),
    (
        c"setAccessibilityExpanded:",
        on_set_expanded as *const c_void,
        ENC_VOID_BOOL,
    ),
    (
        c"isAccessibilityModal",
        on_modal as *const c_void,
        ENC_BOOL_0,
    ),
    (
        c"isAccessibilityProtectedContent",
        on_protected as *const c_void,
        ENC_BOOL_0,
    ),
    (c"accessibilityParent", on_parent as *const c_void, c"@@:"),
    (
        c"accessibilityChildren",
        on_children as *const c_void,
        c"@@:",
    ),
    (
        c"accessibilitySelectedChildren",
        on_selected_children as *const c_void,
        c"@@:",
    ),
    (c"accessibilityWindow", on_window as *const c_void, c"@@:"),
    (
        c"accessibilityTopLevelUIElement",
        on_window as *const c_void,
        c"@@:",
    ),
    (c"accessibilityFrame", on_frame as *const c_void, ENC_FRAME),
];

/// `register_state_methods` attaches state, focus and hierarchy selectors on `OFAccessibilityElement`.
///
/// # Safety
///
/// `cls` must be an un-registered `OFAccessibilityElement` class pair.
pub(crate) unsafe fn register_state_methods(cls: Class) {
    // SAFETY: Caller guarantees `cls` is un-registered and every IMP matches its encoding.
    unsafe { add_methods(cls, STATE_METHODS) };
}

extern "C" fn on_enabled(this: Id, _cmd: Sel) -> Bool {
    catch_panic(NO, || {
        with_live_node(this, |_, _, node| {
            let blocked = node.states.contains(States::DISABLED)
                || node.states.contains(States::INACCESSIBLE);
            if blocked {
                NO
            } else {
                YES
            }
        })
        .unwrap_or(NO)
    })
}

extern "C" fn on_focused(this: Id, _cmd: Sel) -> Bool {
    catch_panic(NO, || {
        with_live_node(this, |_, snap, node| {
            if effective_focus(snap) == Some(node.id) {
                YES
            } else {
                NO
            }
        })
        .unwrap_or(NO)
    })
}

extern "C" fn on_set_focused(this: Id, _cmd: Sel, focused: Bool) {
    catch_app_panic((), || {
        if focused == NO {
            return;
        }
        let target = with_live_node(this, |_, snap, node| {
            (!node.states.contains(States::DISABLED) && in_modal_scope(snap, node.id))
                .then_some(node.id)
        })
        .flatten();
        if let Some(id) = target {
            let _ = perform_a11y_action(id, A11yAction::Focus, None);
        }
    });
}

extern "C" fn on_required(this: Id, _cmd: Sel) -> Bool {
    catch_panic(NO, || state_flag(this, States::REQUIRED))
}

extern "C" fn on_expanded(this: Id, _cmd: Sel) -> Bool {
    catch_panic(NO, || state_flag(this, States::EXPANDED))
}

extern "C" fn on_set_expanded(this: Id, _cmd: Sel, expanded: Bool) {
    catch_app_panic((), || {
        let target = with_live_node(this, |_, snap, node| {
            if node.states.contains(States::DISABLED) || !in_modal_scope(snap, node.id) {
                return None;
            }
            let action = if expanded != NO {
                node.actions.expand.then_some(A11yAction::Expand)?
            } else {
                node.actions.collapse.then_some(A11yAction::Collapse)?
            };
            Some((node.id, action))
        })
        .flatten();
        if let Some((id, action)) = target {
            let _ = perform_a11y_action(id, action, None);
        }
    });
}

extern "C" fn on_modal(this: Id, _cmd: Sel) -> Bool {
    catch_panic(NO, || state_flag(this, States::MODAL))
}

fn state_flag(this: Id, flag: States) -> Bool {
    with_live_node(
        this,
        |_, _, node| if node.states.contains(flag) { YES } else { NO },
    )
    .unwrap_or(NO)
}

extern "C" fn on_protected(this: Id, _cmd: Sel) -> Bool {
    catch_panic(NO, || {
        let protected =
            with_live_node(this, |_, _, node| node.role == Role::SecureTextField).unwrap_or(false);
        if protected {
            let _ = notify::enable_protected_content();
            YES
        } else {
            NO
        }
    })
}

extern "C" fn on_parent(this: Id, _cmd: Sel) -> Id {
    catch_panic(NIL, || {
        let info = with_live_node(this, |state, snap, node| {
            EffectiveTree::build(snap)
                .parent_of(node.id)
                .map(|parent| (parent, state.view))
        })
        .flatten();
        let Some((parent, view)) = info else {
            return NIL;
        };
        if let Some(pid) = parent {
            let ptr = element_ptr_for(pid);
            if !ptr.is_null() {
                return ptr;
            }
        }
        // SAFETY: `view` is the live `OFWView` owned by `STATE` (or null).
        unsafe { retain_autorelease(view) }
    })
}

extern "C" fn on_children(this: Id, _cmd: Sel) -> Id {
    catch_panic(NIL, || {
        let Some(child_ids) = with_live_node(this, |_, snap, node| {
            EffectiveTree::build(snap).children_of(node.id).to_vec()
        }) else {
            return NIL;
        };
        let ptrs = child_element_ptrs(&child_ids);
        // SAFETY: Every pointer in `ptrs` is a live `OFAccessibilityElement` owned by `STATE`.
        unsafe { ns_array(&ptrs) }
    })
}

extern "C" fn on_selected_children(this: Id, _cmd: Sel) -> Id {
    catch_panic(NIL, || {
        let Some(ids) = with_live_node(this, |_, snap, node| {
            EffectiveTree::build(snap)
                .children_of(node.id)
                .iter()
                .copied()
                .filter(|&cid| snap.node(cid).is_some_and(is_child_selected))
                .collect::<Vec<_>>()
        }) else {
            return NIL;
        };
        let ptrs = child_element_ptrs(&ids);
        // SAFETY: Every pointer in `ptrs` is a live `OFAccessibilityElement` owned by `STATE`.
        unsafe { ns_array(&ptrs) }
    })
}

extern "C" fn on_window(this: Id, _cmd: Sel) -> Id {
    catch_panic(NIL, || {
        if with_live_node(this, |_, _, _| ()).is_none() {
            return NIL;
        }
        let pair = try_with_state(|s| s.window_open.then_some((s.window, s.view))).flatten();
        let Some((window, view)) = pair else {
            return NIL;
        };
        if !window.is_null() {
            // SAFETY: `window` is the live `NSWindow` owned by `STATE`.
            return unsafe { retain_autorelease(window) };
        }
        if view.is_null() {
            return NIL;
        }
        // SAFETY: `view` is the live `OFWView` owned by `STATE` and responds to `window`.
        unsafe { retain_autorelease(send_id_0(view, sel(c"window"))) }
    })
}

extern "C" fn on_frame(this: Id, _cmd: Sel) -> NSRect {
    catch_panic(NSRect::default(), || {
        let Some((bounds, view)) = retained_view_handle(this) else {
            return NSRect::default();
        };
        if !bounds.origin().is_finite()
            || !bounds.size().is_finite()
            || bounds.w < 0.0
            || bounds.h < 0.0
        {
            return NSRect::default();
        }
        // SAFETY: `view` is a retained handle to the live `OFWView` (or null).
        unsafe { view_rect_to_screen(view.as_ptr(), bounds) }
    })
}
