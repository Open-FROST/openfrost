//! This module implements standard and custom `NSAccessibility` actions on `OFAccessibilityElement`.

use std::ffi::{c_void, CStr};

use ofw_ui::{A11yAction, A11yNode, A11yResult, Role, States};

use crate::a11y::action_tokens::CustomActionKind;
use crate::a11y::custom_action::{action_token, create_tokenized_action, SYNTHETIC_TOGGLE_LABEL};
use crate::a11y::objc_ext::ns_array;
use crate::a11y::runtime::{add_methods, node_raw_id, with_live_node};
use crate::a11y::tree::{in_modal_scope, EffectiveTree};
use crate::app::{catch_app_panic, try_with_state_mut};
use crate::app_host::perform_a11y_action;
use crate::objc::{
    catch_panic, ns_string, sel, Bool, Class, Id, OwnedObj, Sel, ENC_BOOL_0, ENC_BOOL_1, NIL, NO,
    YES,
};

#[cfg(test)]
#[path = "scroll_tests.rs"]
mod scroll_tests;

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

fn node_accepts_actions(snap: &ofw_ui::A11ySnapshot, node: &A11yNode) -> bool {
    !node.states.contains(States::DISABLED)
        && !node.states.contains(States::INACCESSIBLE)
        && in_modal_scope(snap, node.id)
}

/// `node_offers_custom_actions` reports whether `node` may list custom actions at all: it is not
/// the root, accepts actions and sits in the effective tree `tree` built from `snap`.
pub(crate) fn node_offers_custom_actions(
    snap: &ofw_ui::A11ySnapshot,
    tree: &EffectiveTree,
    node: &A11yNode,
) -> bool {
    node.id != snap.root && node_accepts_actions(snap, node) && tree.contains(node.id)
}

fn run_standard_action(this: Id, action: A11yAction) -> Bool {
    catch_app_panic(NO, || {
        let target = with_live_node(this, |_, snap, node| {
            node_accepts_actions(snap, node).then_some(node.id)
        })
        .flatten();
        let Some(id) = target else {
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
        let plan = with_live_node(this, |_, snap, node| {
            if !node_accepts_actions(snap, node) {
                return None;
            }
            let action = if node.actions.press {
                A11yAction::Press
            } else if node.actions.toggle {
                A11yAction::Toggle
            } else if node.role == Role::RadioButton && node.actions.select {
                A11yAction::Select
            } else {
                return None;
            };
            Some((node.id, action))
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

fn collect_tokenized_actions(this: Id) -> Vec<(String, u64)> {
    let Some(raw) = node_raw_id(this) else {
        return Vec::new();
    };
    try_with_state_mut(|state| {
        if !state.window_open {
            return Vec::new();
        }
        let snap = state.app.a11y_snapshot();
        if snap.locked {
            return Vec::new();
        }
        let Some(node) = snap.nodes.iter().find(|n| n.id.raw() == raw) else {
            return Vec::new();
        };
        if state.a11y.element(node.id) != this
            || !node_offers_custom_actions(&snap, &EffectiveTree::build(&snap), node)
        {
            return Vec::new();
        }
        register_node_actions(&mut state.a11y, node)
    })
    .unwrap_or_default()
}

fn register_node_actions(
    bridge: &mut crate::a11y::A11yBridge,
    node: &A11yNode,
) -> Vec<(String, u64)> {
    let mut kinds: Vec<CustomActionKind> = node
        .actions
        .custom
        .iter()
        .map(|item| CustomActionKind::Widget(item.id.clone()))
        .collect();
    let mut labels: Vec<String> = node
        .actions
        .custom
        .iter()
        .map(|item| ofw_ui::spoken_text(&item.name).into_owned())
        .collect();
    if node.actions.press && node.actions.toggle {
        kinds.push(CustomActionKind::ToggleSelection);
        labels.push(SYNTHETIC_TOGGLE_LABEL.to_string());
    }
    if node.actions.scroll_to {
        kinds.push(CustomActionKind::ScrollTo);
        labels.push("Scroll to visible".into());
    }
    let tokens = bridge.sync_node_custom_actions(node.id, &kinds);
    labels.into_iter().zip(tokens).collect()
}

extern "C" fn on_custom_actions(this: Id, _cmd: Sel) -> Id {
    catch_panic(NIL, || {
        let entries = collect_tokenized_actions(this);
        if entries.is_empty() {
            return NIL;
        }
        let action_sel = sel(c"ofwPerformCustomAction:");
        let owned: Vec<OwnedObj> = entries
            .iter()
            .map(|(name, token)| {
                let ns_name = ns_string(name);
                // SAFETY: `ns_name` is a live `NSString` and `this` is the live receiving element.
                unsafe { create_tokenized_action(ns_name.as_ptr(), this, action_sel, *token) }
            })
            .collect();
        let ptrs: Vec<Id> = owned.iter().map(OwnedObj::as_ptr).collect();
        // SAFETY: Every non-null entry in `ptrs` is kept alive by `owned` during `ns_array`.
        unsafe { ns_array(&ptrs) }
    })
}

fn resolve_custom_action(
    bridge: &crate::a11y::A11yBridge,
    snap: &ofw_ui::A11ySnapshot,
    node: &A11yNode,
    token: u64,
) -> Option<(ofw_ui::NodeId, A11yAction)> {
    if !node_accepts_actions(snap, node) {
        return None;
    }
    let (owner_id, kind) = bridge.lookup_custom_action(token)?;
    if owner_id != node.id {
        return None;
    }
    match kind {
        CustomActionKind::ScrollTo => node
            .actions
            .scroll_to
            .then_some((node.id, A11yAction::ScrollTo)),
        CustomActionKind::ToggleSelection => {
            (node.actions.press && node.actions.toggle).then_some((node.id, A11yAction::Toggle))
        }
        CustomActionKind::Widget(action_id) => node
            .actions
            .custom
            .iter()
            .any(|item| item.id == action_id)
            .then_some((node.id, A11yAction::Custom(action_id))),
    }
}

extern "C" fn on_perform_custom_action(this: Id, _cmd: Sel, action_obj: Id) -> Bool {
    catch_app_panic(NO, || {
        // SAFETY: AppKit passes a live custom action object to `ofwPerformCustomAction:`.
        let Some(token) = (unsafe { action_token(action_obj) }) else {
            return NO;
        };
        let target = with_live_node(this, |state, snap, node| {
            resolve_custom_action(&state.a11y, snap, node, token)
        })
        .flatten();
        let Some((id, action)) = target else {
            return NO;
        };
        if perform_a11y_action(id, action, None) == A11yResult::Handled {
            YES
        } else {
            NO
        }
    })
}
