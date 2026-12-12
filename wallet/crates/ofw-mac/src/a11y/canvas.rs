//! This module installs canvas-level `NSAccessibility` container methods on `OFWView`.

use std::ffi::{c_void, CStr};

use ofw_ui::States;

use crate::a11y::map;
use crate::a11y::objc_ext::{
    ns_array, ns_empty_array, ns_string_autoreleased, retain_autorelease, ENC_HIT_TEST,
};
use crate::a11y::runtime::{add_methods, child_element_ptrs, element_ptr_for};
use crate::app::try_with_state;
use crate::objc::{catch_panic, Bool, Class, Id, NSPoint, Sel, ENC_BOOL_0, NIL, NO};
use crate::text_input_ns::screen_point_to_view;

/// `register_canvas_methods` attaches `NSAccessibility` container selectors on `OFWView`.
///
/// # Safety
///
/// `cls` must be an un-registered `OFWView` class pair.
pub(crate) unsafe fn register_canvas_methods(cls: Class) {
    let methods: &[(&CStr, *const c_void, &CStr)] = &[
        (
            c"isAccessibilityElement",
            on_view_is_element as *const c_void,
            ENC_BOOL_0,
        ),
        (c"accessibilityRole", on_view_role as *const c_void, c"@@:"),
        (
            c"accessibilityChildren",
            on_view_children as *const c_void,
            c"@@:",
        ),
        (
            c"accessibilityFocusedUIElement",
            on_view_focused as *const c_void,
            c"@@:",
        ),
        (
            c"accessibilityHitTest:",
            on_view_hit_test as *const c_void,
            ENC_HIT_TEST,
        ),
    ];
    // SAFETY: Caller guarantees `cls` is un-registered and every IMP matches its encoding.
    unsafe { add_methods(cls, methods) };
}

extern "C" fn on_view_is_element(_this: Id, _cmd: Sel) -> Bool {
    catch_panic(NO, || NO)
}

extern "C" fn on_view_role(_this: Id, _cmd: Sel) -> Id {
    catch_panic(NIL, || ns_string_autoreleased("AXGroup"))
}

extern "C" fn on_view_children(this: Id, _cmd: Sel) -> Id {
    catch_panic(NIL, || {
        if this.is_null() {
            return ns_empty_array();
        }
        let child_ids = try_with_state(|state| {
            if !state.window_open || state.view != this {
                return None;
            }
            let snapshot = state.app.a11y_snapshot();
            if snapshot.locked {
                return None;
            }
            snapshot.node(snapshot.root).map(|r| r.children.clone())
        })
        .flatten();
        let Some(ids) = child_ids else {
            return ns_empty_array();
        };
        let ptrs = child_element_ptrs(&ids);
        // SAFETY: Every pointer in `ptrs` is a live `OFAccessibilityElement` owned by `STATE`.
        unsafe { ns_array(&ptrs) }
    })
}

extern "C" fn on_view_focused(this: Id, _cmd: Sel) -> Id {
    catch_panic(NIL, || {
        if this.is_null() {
            return NIL;
        }
        let target = try_with_state(|state| {
            if !state.window_open || state.view != this {
                return None;
            }
            let snapshot = state.app.a11y_snapshot();
            if snapshot.locked {
                return None;
            }
            let id = snapshot.active_descendant.or(snapshot.focus)?;
            if id == snapshot.root {
                return None;
            }
            let node = snapshot.node(id)?;
            (!node.states.contains(States::INACCESSIBLE)).then_some(id)
        })
        .flatten();
        target.map(element_ptr_for).unwrap_or(NIL)
    })
}

extern "C" fn on_view_hit_test(this: Id, _cmd: Sel, point: NSPoint) -> Id {
    catch_panic(NIL, || {
        if this.is_null() {
            return NIL;
        }
        let matches_view =
            try_with_state(|state| state.window_open && state.view == this) == Some(true);
        if !matches_view {
            return NIL;
        }
        // SAFETY: `this` is the live receiving `OFWView`.
        let Some(local) = (unsafe { screen_point_to_view(this, point) }) else {
            return NIL;
        };
        let lookup = try_with_state(|state| {
            if !state.window_open || state.view != this {
                return None;
            }
            let snapshot = state.app.a11y_snapshot();
            (!snapshot.locked).then(|| map::hit(&snapshot, local))
        })
        .flatten();
        match lookup {
            None => NIL,
            Some(Some(id)) => element_ptr_for(id),
            // SAFETY: `this` is the live receiving `OFWView` over background space.
            Some(None) => unsafe { retain_autorelease(this) },
        }
    })
}
