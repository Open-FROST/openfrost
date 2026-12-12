//! This module constructs leaf and submenu [`A11yNode`] records for [`super::Menu`].

use ofw_font::display_safe;

use crate::access::{A11yNode, A11yValue, NodeId, Role, SetInfo, States};
use crate::event::MenuEntry;
use crate::geometry::Rect;

const MAX_TITLE_CHARS: usize = 160;

pub(super) fn build_submenu_node(
    raw_id: NodeId,
    title: &str,
    bounds: Rect,
    set_info: Option<SetInfo>,
    enabled: bool,
    expanded: bool,
) -> A11yNode {
    let mut node = A11yNode::new(raw_id, Role::MenuItem, title, bounds);
    node.set_info = set_info;
    if !enabled {
        node.states.insert(States::DISABLED);
    } else if expanded {
        node.states.insert(States::EXPANDED);
        node.actions.collapse = true;
        node.actions.focus = true;
    } else {
        node.states.insert(States::COLLAPSED);
        node.actions.expand = true;
        node.actions.press = true;
        node.actions.focus = true;
    }
    node
}

pub(super) fn build_leaf_node(raw_id: NodeId, entry: &MenuEntry, bounds: Rect) -> A11yNode {
    match entry {
        MenuEntry::Item { title, enabled, .. } => {
            let mut n = A11yNode::new(raw_id, Role::MenuItem, safe_title(title, "Item"), bounds);
            set_item_actions(&mut n, *enabled, false, false);
            n
        }
        MenuEntry::CheckItem {
            title,
            enabled,
            checked,
            ..
        } => {
            let role = Role::CheckMenuItem;
            build_check_node(raw_id, role, title, bounds, *enabled, *checked)
        }
        MenuEntry::RadioItem {
            title,
            enabled,
            checked,
            ..
        } => {
            let role = Role::RadioMenuItem;
            build_check_node(raw_id, role, title, bounds, *enabled, *checked)
        }
        MenuEntry::Separator | MenuEntry::Submenu { .. } => {
            A11yNode::new(raw_id, Role::Separator, String::new(), bounds)
        }
    }
}

fn build_check_node(
    raw_id: NodeId,
    role: Role,
    title: &str,
    bounds: Rect,
    enabled: bool,
    checked: bool,
) -> A11yNode {
    let fallback = if role == Role::CheckMenuItem {
        "Option"
    } else {
        "Choice"
    };
    let mut n = A11yNode::new(raw_id, role, safe_title(title, fallback), bounds);
    n.value = Some(A11yValue::Bool(checked));
    n.states.set(States::CHECKED, checked);
    let is_check = role == Role::CheckMenuItem;
    set_item_actions(&mut n, enabled, is_check, !is_check);
    n
}

fn set_item_actions(node: &mut A11yNode, enabled: bool, toggle: bool, select: bool) {
    if !enabled {
        node.states.insert(States::DISABLED);
        return;
    }
    node.actions.press = true;
    node.actions.focus = true;
    node.actions.toggle = toggle;
    node.actions.select = select;
}

pub(super) fn safe_title(raw: &str, fallback: &str) -> String {
    let safe = display_safe(raw, MAX_TITLE_CHARS);
    if safe.trim().is_empty() {
        fallback.to_string()
    } else {
        safe
    }
}

pub(super) fn format_path(path: &[usize]) -> String {
    path.iter()
        .map(usize::to_string)
        .collect::<Vec<_>>()
        .join(".")
}
