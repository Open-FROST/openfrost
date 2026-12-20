//! This module constructs leaf and submenu [`A11yNode`] records and durable keys for
//! [`super::Menu`].

use super::paint_entry::entry_shortcut;
use crate::access::{A11yNode, A11yValue, NodeId, Role, SetInfo, States};
use crate::access_escape::a11y_label;
use crate::event::MenuEntry;
use crate::geometry::Rect;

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
    let mut node = leaf_node_base(raw_id, entry, bounds);
    if let Some(hint) = entry_shortcut(entry) {
        node.description = Some(format!("Shortcut {}", a11y_label(&hint, "")));
    }
    node
}

fn leaf_node_base(raw_id: NodeId, entry: &MenuEntry, bounds: Rect) -> A11yNode {
    if let Some((role, title, en, ch)) = check_or_radio(entry) {
        return build_check_node(raw_id, role, title, bounds, en, ch);
    }
    match entry {
        MenuEntry::Item { title, enabled, .. } => {
            let mut n = A11yNode::new(raw_id, Role::MenuItem, a11y_label(title, "Item"), bounds);
            set_item_actions(&mut n, *enabled, false, false);
            n
        }
        _ => A11yNode::new(raw_id, Role::Separator, String::new(), bounds),
    }
}

fn check_or_radio(entry: &MenuEntry) -> Option<(Role, &str, bool, bool)> {
    match entry {
        MenuEntry::CheckItem {
            title,
            enabled,
            checked,
            ..
        } => Some((Role::CheckMenuItem, title, *enabled, *checked)),
        MenuEntry::RadioItem {
            title,
            enabled,
            checked,
            ..
        } => Some((Role::RadioMenuItem, title, *enabled, *checked)),
        _ => None,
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
    let mut n = A11yNode::new(raw_id, role, a11y_label(title, fallback), bounds);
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

pub(super) fn entry_key_tag(entry: &MenuEntry, depth: usize) -> String {
    match entry {
        MenuEntry::Item { id, .. }
        | MenuEntry::CheckItem { id, .. }
        | MenuEntry::RadioItem { id, .. } => format!("cmd-{id}"),
        // Command IDs are the persistent identifiers in MenuSpec. Preserve grouping
        // but ignore presentation order, title changes, separators and enabled state.
        MenuEntry::Submenu { spec, .. } if depth + 1 < super::actions::MAX_SUBMENU_DEPTH => {
            let mut keys: Vec<_> = spec
                .items
                .iter()
                .filter(|e| !matches!(e, MenuEntry::Separator))
                .map(|e| entry_key_tag(e, depth + 1))
                .collect();
            keys.sort_unstable();
            format!("sub({})", keys.join(","))
        }
        MenuEntry::Submenu { .. } => "depth-limit".to_string(),
        MenuEntry::Separator => "sep".to_string(),
    }
}
