//! This module implements `setAccessibilityValue:` on `OFAccessibilityElement`.

use std::mem::transmute;

use ofw_ui::{A11yAction, A11yNode, A11yValue, Role, States};

use crate::a11y::runtime::with_live_node;
use crate::a11y::tree::in_modal_scope;
use crate::app::catch_app_panic;
use crate::app_host::perform_a11y_action;
use crate::objc::{class, from_ns_string, objc_msgSend, sel, Id, Sel, YES};
use crate::objc_msg::{send_bool_1_id, send_f64_0};

enum SetValuePlan {
    Text,
    Range { min: f64, max: f64, step: f64 },
    Int,
    Bool,
}

pub(crate) extern "C" fn on_set_value(this: Id, _cmd: Sel, val_obj: Id) {
    catch_app_panic((), || {
        if val_obj.is_null() {
            return;
        }
        let target = with_live_node(this, |_, snap, node| {
            let blocked = node.role == Role::SecureTextField
                || node.states.contains(States::READ_ONLY)
                || node.states.contains(States::DISABLED)
                || !in_modal_scope(snap, node.id);
            (!blocked)
                .then(|| plan_set_value(node))
                .flatten()
                .map(|p| (node.id, p))
        })
        .flatten();
        let Some((id, (action, plan))) = target else {
            return;
        };
        // SAFETY: AppKit passes a live Foundation object to `setAccessibilityValue:`.
        if let Some(val) = unsafe { decode_ns_value(val_obj, plan) } {
            let _ = perform_a11y_action(id, action, Some(val));
        }
    });
}

fn plan_set_value(node: &A11yNode) -> Option<(A11yAction, SetValuePlan)> {
    if node.actions.set_text {
        return Some((A11yAction::SetText, SetValuePlan::Text));
    }
    if !node.actions.set_value {
        return None;
    }
    let kind = match node.value {
        Some(A11yValue::Range { min, max, step, .. }) => SetValuePlan::Range { min, max, step },
        Some(A11yValue::Int { .. }) => SetValuePlan::Int,
        Some(A11yValue::Bool(_)) => SetValuePlan::Bool,
        _ => SetValuePlan::Text,
    };
    Some((A11yAction::SetValue, kind))
}

/// # Safety
///
/// `val_obj` must be a live non-null Objective-C object.
unsafe fn decode_ns_value(val_obj: Id, plan: SetValuePlan) -> Option<A11yValue> {
    // SAFETY: `val_obj` is live by caller contract and responds to `isKindOfClass:`.
    let is_str = unsafe { is_kind_of(val_obj, c"NSString") };
    // SAFETY: `val_obj` is live by caller contract and responds to `isKindOfClass:`.
    let is_num = unsafe { is_kind_of(val_obj, c"NSNumber") };
    match plan {
        SetValuePlan::Text if is_str => {
            // SAFETY: `is_str` verified `val_obj` is an `NSString`.
            unsafe { from_ns_string(val_obj) }.map(|text| A11yValue::Text(text.into()))
        }
        // SAFETY: `is_num` verified `val_obj` is an `NSNumber`.
        SetValuePlan::Range { min, max, step } if is_num => unsafe {
            decode_range_number(val_obj, min, max, step)
        },
        SetValuePlan::Int if is_num => {
            // SAFETY: `is_num` verified `val_obj` is an `NSNumber`.
            let n = unsafe { ns_number_i64_value(val_obj) };
            Some(A11yValue::Int {
                value: Some(n),
                text: Default::default(),
            })
        }
        SetValuePlan::Bool if is_num => {
            // SAFETY: `is_num` verified `val_obj` is an `NSNumber`.
            let n = unsafe { ns_number_i64_value(val_obj) };
            Some(A11yValue::Bool(n != 0))
        }
        _ => None,
    }
}

/// # Safety
///
/// `obj` must be a live non-null Objective-C object.
unsafe fn is_kind_of(obj: Id, cls_name: &std::ffi::CStr) -> bool {
    // SAFETY: `obj` is live by caller contract and responds to `isKindOfClass:`.
    unsafe { send_bool_1_id(obj, sel(c"isKindOfClass:"), class(cls_name)) == YES }
}

/// # Safety
///
/// `val_obj` must be a live `NSNumber` instance.
unsafe fn decode_range_number(val_obj: Id, min: f64, max: f64, step: f64) -> Option<A11yValue> {
    // SAFETY: `NSNumber` responds to `doubleValue`.
    let v = unsafe { send_f64_0(val_obj, sel(c"doubleValue")) };
    // Matches `ofw-ui`'s snapshot validator: finite ordered bounds and a value inside them.
    if !v.is_finite() || !min.is_finite() || !max.is_finite() || min > max || v < min || v > max {
        return None;
    }
    Some(A11yValue::Range {
        value: Some(v),
        min,
        max,
        step,
        text: Default::default(),
    })
}

/// # Safety
///
/// `val_obj` must be a live `NSNumber` instance.
unsafe fn ns_number_i64_value(val_obj: Id) -> i64 {
    // SAFETY: `NSNumber` implements `longLongValue` with `i64 (id, SEL)`.
    unsafe {
        let f: extern "C" fn(Id, Sel) -> i64 = transmute(objc_msgSend as *const ());
        f(val_obj, sel(c"longLongValue"))
    }
}
