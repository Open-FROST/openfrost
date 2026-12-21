//! This module implements identity, label, help and value getters on `OFAccessibilityElement`.

use std::ffi::{c_void, CStr};

use ofw_ui::{spoken_text, A11yNode, A11yValue, Role, States};

use crate::a11y::element_set::on_set_value;
use crate::a11y::map;
use crate::a11y::objc_ext::{ns_number_f64, ns_number_i64, ns_number_int, ns_string_autoreleased};
use crate::a11y::runtime::{add_methods, with_live_node};
use crate::a11y::value::{extract_exposed_value, range_limits, value_description, ExposedValue};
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
        c"setAccessibilityValue:",
        on_set_value as *const c_void,
        c"v@:@",
    ),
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

fn speech_string(sanitized: &str) -> Id {
    ns_string_autoreleased(&spoken_text(sanitized))
}

extern "C" fn on_label(this: Id, _cmd: Sel) -> Id {
    catch_panic(NIL, || {
        let name = with_live_node(this, |_, _, node| {
            (!node.name.is_empty()).then(|| node.name.clone())
        })
        .flatten();
        name.as_deref().map(speech_string).unwrap_or(NIL)
    })
}

extern "C" fn on_title(this: Id, _cmd: Sel) -> Id {
    catch_panic(NIL, || {
        let title = with_live_node(this, |_, _, node| {
            (uses_title(node.role) && !node.name.is_empty()).then(|| node.name.clone())
        })
        .flatten();
        title.as_deref().map(speech_string).unwrap_or(NIL)
    })
}

fn spoken_value(node: &A11yNode) -> Option<ExposedValue> {
    let mut value = extract_exposed_value(node)?;
    if let ExposedValue::Text(text) = &mut value {
        // Editable values and navigable identifiers share their string with
        // range queries. A separate, escaped summary can still carry tokens.
        let field = matches!(node.role, Role::TextField | Role::SearchField);
        let exact = node.text.as_ref().is_some_and(|info| info.value == *text);
        if !field && !exact {
            if let std::borrow::Cow::Owned(words) = spoken_text(text) {
                *text = words;
            }
        }
    }
    Some(value)
}

extern "C" fn on_value(this: Id, _cmd: Sel) -> Id {
    catch_panic(NIL, || {
        let value = with_live_node(this, |_, _, node| spoken_value(node)).flatten();
        match value {
            Some(ExposedValue::Text(text)) => ns_string_autoreleased(&text),
            Some(ExposedValue::I64(num)) => ns_number_i64(num),
            Some(ExposedValue::Int(num)) => ns_number_int(num),
            Some(ExposedValue::F64(num)) => ns_number_f64(num),
            None => NIL,
        }
    })
}

extern "C" fn on_value_desc(this: Id, _cmd: Sel) -> Id {
    catch_panic(NIL, || {
        let desc = with_live_node(this, |_, _, node| {
            let plain = node.role != Role::SecureTextField;
            plain
                .then(|| value_description(node).map(str::to_owned))
                .flatten()
        })
        .flatten();
        desc.as_deref().map(speech_string).unwrap_or(NIL)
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
        let [min, max] = range_limits(node);
        let bound = if is_min { min } else { max };
        bound.filter(|_| node.role != Role::SecureTextField)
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
        help.as_deref().map(speech_string).unwrap_or(NIL)
    })
}
