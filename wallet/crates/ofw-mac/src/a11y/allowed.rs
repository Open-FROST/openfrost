//! This module gates `NSAccessibility` selectors by role, state and node metadata.

use std::ffi::{c_void, CStr};

use ofw_ui::{A11yNode, A11yValue, Role, States};

use crate::a11y::element::{has_value_description, is_checkable, uses_title};
use crate::a11y::map;
use crate::a11y::objc_ext::ENC_BOOL_SEL;
use crate::a11y::runtime::{add_methods, with_live_node};
use crate::objc::{catch_panic, from_ns_string, sel, Bool, Class, Id, Sel, ENC_BOOL_1, NO, YES};

const CORE_READ_SELECTORS: &[&CStr] = &[
    c"isAccessibilityElement",
    c"accessibilityNotifiesWhenDestroyed",
    c"accessibilityRole",
    c"accessibilityRoleDescription",
    c"accessibilityLabel",
    c"accessibilityHelp",
    c"isAccessibilityEnabled",
    c"isAccessibilityFocused",
    c"isAccessibilityRequired",
    c"accessibilityParent",
    c"accessibilityChildren",
    c"accessibilityWindow",
    c"accessibilityTopLevelUIElement",
    c"accessibilityFrame",
];

const TEXT_READ_SELECTORS: &[&CStr] = &[
    c"accessibilityNumberOfCharacters",
    c"accessibilitySelectedText",
    c"accessibilitySelectedTextRange",
    c"accessibilityVisibleCharacterRange",
    c"accessibilityInsertionPointLineNumber",
    c"accessibilityStringForRange:",
    c"accessibilityRangeForPosition:",
    c"accessibilityLineForIndex:",
    c"accessibilityFrameForRange:",
];

const TABLE_SELECTORS: &[&CStr] = &[
    c"accessibilityRowCount",
    c"accessibilityColumnCount",
    c"accessibilityHeader",
    c"accessibilityColumnHeaderUIElements",
    c"accessibilityColumns",
    c"accessibilityVisibleColumns",
    c"accessibilityRowHeaderUIElements",
    c"accessibilityCellForColumn:row:",
];

const ROW_LIST_SELECTORS: &[&CStr] = &[
    c"accessibilityRows",
    c"accessibilityVisibleRows",
    c"accessibilitySelectedRows",
];

/// `register_allowed_method` attaches selector-gating and settable methods on `OFAccessibilityElement`.
///
/// # Safety
///
/// `cls` must be an un-registered `OFAccessibilityElement` class pair.
pub(crate) unsafe fn register_allowed_method(cls: Class) {
    let methods = &[
        (
            c"isAccessibilitySelectorAllowed:",
            on_selector_allowed as *const c_void,
            ENC_BOOL_SEL,
        ),
        (
            c"accessibilityIsAttributeSettable:",
            on_is_attribute_settable as *const c_void,
            ENC_BOOL_1,
        ),
    ];
    // SAFETY: Caller guarantees `cls` is un-registered and every IMP matches its type encoding.
    unsafe { add_methods(cls, methods) };
}

extern "C" fn on_selector_allowed(this: Id, _cmd: Sel, selector: Sel) -> Bool {
    catch_panic(NO, || {
        if selector.is_null() {
            return NO;
        }
        with_live_node(this, |_, _, node| {
            if selector_allowed_for(node, selector) {
                YES
            } else {
                NO
            }
        })
        .unwrap_or(NO)
    })
}

extern "C" fn on_is_attribute_settable(this: Id, _cmd: Sel, attr: Id) -> Bool {
    catch_panic(NO, || {
        if attr.is_null() {
            return NO;
        }
        // SAFETY: AppKit passes an `NSString` attribute name to `accessibilityIsAttributeSettable:`.
        let Some(name) = (unsafe { from_ns_string(attr) }) else {
            return NO;
        };
        let Some(setter) = settable_selector(&name) else {
            return NO;
        };
        with_live_node(this, |_, _, node| {
            if selector_allowed_for(node, setter) {
                YES
            } else {
                NO
            }
        })
        .unwrap_or(NO)
    })
}

fn settable_selector(attr: &str) -> Option<Sel> {
    match attr {
        "AXFocused" => Some(sel(c"setAccessibilityFocused:")),
        "AXExpanded" => Some(sel(c"setAccessibilityExpanded:")),
        "AXSelectedTextRange" => Some(sel(c"setAccessibilitySelectedTextRange:")),
        _ => None,
    }
}

fn selector_allowed_for(node: &A11yNode, selector: Sel) -> bool {
    if node.states.contains(States::INACCESSIBLE) {
        return false;
    }
    action_selector_allowed(node, selector)
        .or_else(|| text_selector_allowed(node, selector))
        .or_else(|| table_selector_allowed(node, selector))
        .or_else(|| value_selector_allowed(node, selector))
        .unwrap_or_else(|| misc_selector_allowed(node, selector))
}

fn action_selector_allowed(node: &A11yNode, selector: Sel) -> Option<bool> {
    let active =
        !node.states.contains(States::DISABLED) && !node.states.contains(States::INACCESSIBLE);
    let pairs: &[(&CStr, bool)] = &[
        (
            c"accessibilityPerformPress",
            node.actions.press || node.actions.toggle,
        ),
        (c"accessibilityPerformConfirm", node.actions.press),
        (c"accessibilityPerformIncrement", node.actions.increment),
        (c"accessibilityPerformDecrement", node.actions.decrement),
        (c"accessibilityPerformShowMenu", node.actions.show_menu),
        (c"accessibilityPerformPick", node.actions.select),
        (c"accessibilityPerformCancel", node.actions.cancel),
        (
            c"accessibilityCustomActions",
            !node.actions.custom.is_empty(),
        ),
        (c"setAccessibilityFocused:", node.actions.focus),
        (
            c"setAccessibilityExpanded:",
            node.actions.expand || node.actions.collapse,
        ),
    ];
    pairs
        .iter()
        .find_map(|&(name, ok)| (selector == sel(name)).then_some(active && ok))
}

fn text_selector_allowed(node: &A11yNode, selector: Sel) -> Option<bool> {
    let plain_text = node.role != Role::SecureTextField && node.text.is_some();
    if selector == sel(c"setAccessibilitySelectedTextRange:") {
        let writable = !node.states.contains(States::READ_ONLY)
            && !node.states.contains(States::DISABLED)
            && !node.states.contains(States::INACCESSIBLE);
        return Some(plain_text && writable);
    }
    if TEXT_READ_SELECTORS.iter().any(|name| selector == sel(name)) {
        return Some(plain_text);
    }
    None
}

fn table_selector_allowed(node: &A11yNode, selector: Sel) -> Option<bool> {
    if TABLE_SELECTORS.iter().any(|name| selector == sel(name)) {
        return Some(node.role == Role::Table);
    }
    if ROW_LIST_SELECTORS.iter().any(|name| selector == sel(name)) {
        return Some(matches!(node.role, Role::Table | Role::List));
    }
    row_cell_selector_allowed(node, selector)
}

fn row_cell_selector_allowed(node: &A11yNode, selector: Sel) -> Option<bool> {
    let is_row = matches!(node.role, Role::Row | Role::ListItem);
    let selectable = matches!(
        node.role,
        Role::Row | Role::ListItem | Role::Cell | Role::MenuItem | Role::RadioButton
    );
    let has_sort =
        node.role == Role::ColumnHeader || node.table_info.is_some_and(|t| t.sort.is_some());
    let has_row = node.table_info.is_some_and(|t| t.row.is_some());
    let has_col = node.table_info.is_some_and(|t| t.col.is_some());
    let pairs: &[(&CStr, bool)] = &[
        (c"accessibilitySortDirection", has_sort),
        (c"accessibilityIndex", is_row),
        (c"isAccessibilitySelected", selectable),
        (c"accessibilityRowIndexRange", has_row),
        (c"accessibilityColumnIndexRange", has_col),
    ];
    pairs
        .iter()
        .find_map(|&(name, ok)| (selector == sel(name)).then_some(ok))
}

fn value_selector_allowed(node: &A11yNode, selector: Sel) -> Option<bool> {
    let plain = node.role != Role::SecureTextField;
    let show_value = plain
        && node.role != Role::ColumnHeader
        && (node.value.is_some() || is_checkable(node.role));
    let is_range = matches!(node.value, Some(A11yValue::Range { .. }));
    let pairs: &[(&CStr, bool)] = &[
        (c"accessibilityValue", show_value),
        (
            c"accessibilityValueDescription",
            plain && has_value_description(node),
        ),
        (c"accessibilityMinValue", plain && is_range),
        (c"accessibilityMaxValue", plain && is_range),
        (
            c"isAccessibilityProtectedContent",
            node.role == Role::SecureTextField,
        ),
    ];
    pairs
        .iter()
        .find_map(|&(name, ok)| (selector == sel(name)).then_some(ok))
}

fn misc_selector_allowed(node: &A11yNode, selector: Sel) -> bool {
    let modal = matches!(node.role, Role::Dialog | Role::AlertDialog)
        || node.states.contains(States::MODAL);
    let expandable = node.states.contains(States::EXPANDED)
        || node.states.contains(States::COLLAPSED)
        || node.actions.expand
        || node.actions.collapse;
    let pairs: &[(&CStr, bool)] = &[
        (c"accessibilityTitle", uses_title(node.role)),
        (c"accessibilitySubrole", map::ns_role(node.role).1.is_some()),
        (c"isAccessibilityModal", modal),
        (c"isAccessibilityExpanded", expandable),
    ];
    pairs
        .iter()
        .find_map(|&(name, ok)| (selector == sel(name)).then_some(ok))
        .unwrap_or_else(|| CORE_READ_SELECTORS.iter().any(|name| selector == sel(name)))
}
