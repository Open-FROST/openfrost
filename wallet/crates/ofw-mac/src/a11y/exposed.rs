//! The value getter and notification planner share the same speech and range semantics.
use super::{is_checkable_role, ExposedValue};
use ofw_ui::{A11yNode, A11ySnapshot, A11yValue, NodeId, Role, States};

fn spoken_value(node: &A11yNode, text: &ofw_ui::A11yText) -> String {
    let editable = matches!(node.role, Role::TextField | Role::SearchField)
        || node.states.contains(States::EDITABLE)
        || node.actions.set_text;
    if editable
        || node
            .text
            .as_ref()
            .is_some_and(|info| info.value == text.as_str())
    {
        ofw_ui::display_safe(text, usize::MAX)
    } else {
        ofw_ui::spoken_text(text).into_owned()
    }
}

/// `extract_exposed_value` computes the value returned by `accessibilityValue` for `node`.
pub(crate) fn extract_exposed_value(node: &A11yNode) -> Option<ExposedValue> {
    if matches!(node.role, Role::SecureTextField | Role::ColumnHeader) {
        return None;
    }
    use Role::{ProgressBar, Slider, SpinButton};
    let numeric = matches!(node.role, Slider | SpinButton | ProgressBar);
    match &node.value {
        Some(A11yValue::Text(text)) => Some(ExposedValue::Text(spoken_value(node, text))),
        Some(A11yValue::Int { value, .. }) if numeric => value.map(ExposedValue::I64),
        Some(A11yValue::Int { text, .. }) => Some(ExposedValue::Text(spoken_value(node, text))),
        Some(A11yValue::Bool(checked)) => Some(check_state_value(node.states, *checked)),
        Some(A11yValue::Range { value, .. }) => {
            value.filter(|v| v.is_finite()).map(ExposedValue::F64)
        }
        None if is_checkable_role(node.role) => {
            let checked = node.states.contains(States::CHECKED)
                || (node.role == Role::RadioButton && node.states.contains(States::SELECTED));
            Some(check_state_value(node.states, checked))
        }
        None => node
            .text
            .as_ref()
            .map(|t| ExposedValue::Text(ofw_ui::display_safe(&t.value, usize::MAX))),
    }
}

/// `states_set_value` reports whether the states of `id` set its exposed value, as a check box's
/// do, so a state change can change the value.
pub(crate) fn states_set_value(snapshot: &A11ySnapshot, id: NodeId) -> bool {
    snapshot.node(id).is_some_and(|node| match node.value {
        Some(A11yValue::Bool(_)) => true,
        None => is_checkable_role(node.role),
        Some(_) => false,
    })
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

/// `range_limits` returns the finite minimum and maximum of a range value, which
/// `accessibilityMinValue` and `accessibilityMaxValue` expose.
pub(crate) fn range_limits(node: &A11yNode) -> [Option<f64>; 2] {
    match node.value {
        Some(A11yValue::Range { min, max, .. }) => [min, max].map(|v| v.is_finite().then_some(v)),
        _ => [None, None],
    }
}

/// `value_description` returns the readable text of a number or range value, which
/// `accessibilityValueDescription` exposes, when it is not empty.
pub(crate) fn value_description(node: &A11yNode) -> Option<&ofw_ui::A11yText> {
    match &node.value {
        Some(A11yValue::Int { text, .. } | A11yValue::Range { text, .. }) if !text.is_empty() => {
            Some(text)
        }
        _ => None,
    }
}
