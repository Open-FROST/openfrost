//! This module implements identity, label, help and value getters on `OFAccessibilityElement`.

use std::ffi::{c_void, CStr};

use ofw_ui::{A11yNode, A11yValue, Role, States};

use crate::a11y::map;
use crate::a11y::objc_ext::{ns_number_f64, ns_number_i64, ns_number_int, ns_string_autoreleased};
use crate::a11y::runtime::{add_methods, with_live_node};
use crate::objc::{catch_panic, Bool, Class, Id, Sel, ENC_BOOL_0, NIL, NO, YES};

const IDENTITY_METHODS: &[(&CStr, *const c_void, &CStr)] = &[
    (
        c"isAccessibilityElement",
        on_is_element as *const c_void,
        ENC_BOOL_0,
    ),
    (
        c"accessibilityNotifiesWhenDestroyed",
        on_notifies_destroyed as *const c_void,
        ENC_BOOL_0,
    ),
    (c"accessibilityRole", on_role as *const c_void, c"@@:"),
    (c"accessibilitySubrole", on_subrole as *const c_void, c"@@:"),
    (c"accessibilityLabel", on_label as *const c_void, c"@@:"),
    (c"accessibilityTitle", on_title as *const c_void, c"@@:"),
    (c"accessibilityValue", on_value as *const c_void, c"@@:"),
    (
        c"accessibilityValueDescription",
        on_value_desc as *const c_void,
        c"@@:",
    ),
    (
        c"accessibilityMinValue",
        on_min_value as *const c_void,
        c"@@:",
    ),
    (
        c"accessibilityMaxValue",
        on_max_value as *const c_void,
        c"@@:",
    ),
    (c"accessibilityHelp", on_help as *const c_void, c"@@:"),
];

/// `register_element_methods` attaches identity and value selectors on `OFAccessibilityElement`.
///
/// # Safety
///
/// `cls` must be an un-registered `OFAccessibilityElement` class pair.
pub(crate) unsafe fn register_element_methods(cls: Class) {
    // SAFETY: Caller guarantees `cls` is un-registered and every IMP matches its encoding.
    unsafe { add_methods(cls, IDENTITY_METHODS) };
}

pub(crate) fn uses_title(role: Role) -> bool {
    matches!(
        role,
        Role::Button
            | Role::MenuItem
            | Role::CheckMenuItem
            | Role::RadioMenuItem
            | Role::ColumnHeader
            | Role::Link
    )
}

pub(crate) fn is_checkable(role: Role) -> bool {
    matches!(
        role,
        Role::CheckBox | Role::RadioButton | Role::CheckMenuItem | Role::RadioMenuItem
    )
}

pub(crate) fn has_value_description(node: &A11yNode) -> bool {
    match &node.value {
        Some(A11yValue::Int { text, .. } | A11yValue::Range { text, .. }) => !text.is_empty(),
        _ => false,
    }
}

extern "C" fn on_is_element(this: Id, _cmd: Sel) -> Bool {
    catch_panic(NO, || {
        with_live_node(this, |_, _, node| {
            if node.states.contains(States::INACCESSIBLE) {
                NO
            } else {
                YES
            }
        })
        .unwrap_or(NO)
    })
}

extern "C" fn on_notifies_destroyed(_this: Id, _cmd: Sel) -> Bool {
    catch_panic(YES, || YES)
}

extern "C" fn on_role(this: Id, _cmd: Sel) -> Id {
    catch_panic(NIL, || {
        let role = with_live_node(this, |_, _, node| map::ns_role(node.role).0);
        role.map(ns_string_autoreleased).unwrap_or(NIL)
    })
}

extern "C" fn on_subrole(this: Id, _cmd: Sel) -> Id {
    catch_panic(NIL, || {
        let sub = with_live_node(this, |_, _, node| map::ns_role(node.role).1).flatten();
        sub.map(ns_string_autoreleased).unwrap_or(NIL)
    })
}

extern "C" fn on_label(this: Id, _cmd: Sel) -> Id {
    catch_panic(NIL, || {
        let name = with_live_node(this, |_, _, node| {
            (!node.name.is_empty()).then(|| node.name.clone())
        })
        .flatten();
        name.as_deref().map(ns_string_autoreleased).unwrap_or(NIL)
    })
}

extern "C" fn on_title(this: Id, _cmd: Sel) -> Id {
    catch_panic(NIL, || {
        let title = with_live_node(this, |_, _, node| {
            (uses_title(node.role) && !node.name.is_empty()).then(|| node.name.clone())
        })
        .flatten();
        title.as_deref().map(ns_string_autoreleased).unwrap_or(NIL)
    })
}

enum ExposedValue {
    Text(String),
    I64(i64),
    Int(i32),
    F64(f64),
}

extern "C" fn on_value(this: Id, _cmd: Sel) -> Id {
    catch_panic(NIL, || {
        let value = with_live_node(this, |_, _, node| extract_value(node)).flatten();
        match value {
            Some(ExposedValue::Text(text)) => ns_string_autoreleased(&text),
            Some(ExposedValue::I64(num)) => ns_number_i64(num),
            Some(ExposedValue::Int(num)) => ns_number_int(num),
            Some(ExposedValue::F64(num)) => ns_number_f64(num),
            None => NIL,
        }
    })
}

fn extract_value(node: &A11yNode) -> Option<ExposedValue> {
    if matches!(node.role, Role::SecureTextField | Role::ColumnHeader) {
        return None;
    }
    let numeric = matches!(
        node.role,
        Role::Slider | Role::SpinButton | Role::ProgressBar
    );
    match &node.value {
        Some(A11yValue::Text(text)) => Some(ExposedValue::Text(text.clone())),
        Some(A11yValue::Int { value, .. }) if numeric => value.map(ExposedValue::I64),
        Some(A11yValue::Int { text, .. }) => Some(ExposedValue::Text(text.clone())),
        Some(A11yValue::Bool(checked)) => Some(check_state_value(node.states, *checked)),
        Some(A11yValue::Range { value, .. }) => {
            value.filter(|v| v.is_finite()).map(ExposedValue::F64)
        }
        None if is_checkable(node.role) => Some(check_state_value(
            node.states,
            node.states.contains(States::CHECKED),
        )),
        None => None,
    }
}

fn check_state_value(states: States, checked: bool) -> ExposedValue {
    if states.contains(States::MIXED) {
        ExposedValue::Int(2)
    } else if checked {
        ExposedValue::Int(1)
    } else {
        ExposedValue::Int(0)
    }
}

extern "C" fn on_value_desc(this: Id, _cmd: Sel) -> Id {
    catch_panic(NIL, || {
        let desc = with_live_node(this, |_, _, node| {
            if node.role == Role::SecureTextField {
                return None;
            }
            match &node.value {
                Some(A11yValue::Int { text, .. } | A11yValue::Range { text, .. })
                    if !text.is_empty() =>
                {
                    Some(text.clone())
                }
                _ => None,
            }
        })
        .flatten();
        desc.as_deref().map(ns_string_autoreleased).unwrap_or(NIL)
    })
}

extern "C" fn on_min_value(this: Id, _cmd: Sel) -> Id {
    catch_panic(NIL, || range_bound(this, true))
}

extern "C" fn on_max_value(this: Id, _cmd: Sel) -> Id {
    catch_panic(NIL, || range_bound(this, false))
}

fn range_bound(this: Id, is_min: bool) -> Id {
    let val = with_live_node(this, |_, _, node| {
        if node.role == Role::SecureTextField {
            return None;
        }
        match node.value {
            Some(A11yValue::Range { min, max, .. }) => {
                let bound = if is_min { min } else { max };
                bound.is_finite().then_some(bound)
            }
            _ => None,
        }
    })
    .flatten();
    val.map(ns_number_f64).unwrap_or(NIL)
}

extern "C" fn on_help(this: Id, _cmd: Sel) -> Id {
    catch_panic(NIL, || {
        let help = with_live_node(this, |_, _, node| {
            node.description.as_ref().filter(|d| !d.is_empty()).cloned()
        })
        .flatten();
        help.as_deref().map(ns_string_autoreleased).unwrap_or(NIL)
    })
}
