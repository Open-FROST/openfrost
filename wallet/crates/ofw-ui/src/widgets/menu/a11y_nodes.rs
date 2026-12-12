//! This module constructs leaf and submenu [`A11yNode`] records and durable keys for
//! [`super::Menu`].

use std::collections::BTreeMap;

use ofw_font::display_safe;

use super::paint_entry::entry_shortcut;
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
    let mut node = leaf_node_base(raw_id, entry, bounds);
    if let Some(hint) = entry_shortcut(entry) {
        node.description = Some(format!("Shortcut {hint}"));
    }
    node
}

fn leaf_node_base(raw_id: NodeId, entry: &MenuEntry, bounds: Rect) -> A11yNode {
    if let Some((role, title, en, ch)) = check_or_radio(entry) {
        return build_check_node(raw_id, role, title, bounds, en, ch);
    }
    match entry {
        MenuEntry::Item { title, enabled, .. } => {
            let mut n = A11yNode::new(raw_id, Role::MenuItem, safe_title(title, "Item"), bounds);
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

pub(super) fn durable_entry_key(
    scope: &str,
    entry: &MenuEntry,
    seen: &mut BTreeMap<String, usize>,
) -> String {
    let base = entry_key_base(scope, entry);
    let count = seen.entry(base.clone()).or_insert(0);
    let key = if *count == 0 {
        base
    } else {
        format!("{base}#{}", *count)
    };
    *count += 1;
    key
}

fn entry_key_base(scope: &str, entry: &MenuEntry) -> String {
    let tagged = match entry {
        MenuEntry::Item { id, .. }
        | MenuEntry::CheckItem { id, .. }
        | MenuEntry::RadioItem { id, .. } => return format!("cmd-{id}"),
        MenuEntry::Submenu { title, .. } => format!("sub-{}", safe_title(title, "Submenu")),
        MenuEntry::Separator => "sep".to_string(),
    };
    if scope.is_empty() {
        tagged
    } else {
        format!("{scope}/{tagged}")
    }
}
