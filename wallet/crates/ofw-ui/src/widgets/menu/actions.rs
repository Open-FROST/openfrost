//! This module handles accessibility actions, depth-aware selectability and shortcut lookup for
//! [`super::Menu`].

use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};

use super::paint_entry::shortcut_is_reachable;
use super::{Menu, MenuCommandOut};
use crate::access::{A11yAction, A11yResult, NodeId};
use crate::action_scope::run_with_action_cx;
use crate::event::{Key, MenuEntry, MenuSpec, Mods};
use crate::event_cx::Entry;

pub(super) const MAX_SUBMENU_DEPTH: usize = 8;

impl Menu {
    pub(super) fn perform_menu_a11y(&mut self, id: NodeId, action: A11yAction) -> A11yResult {
        if id == self.id {
            return match action {
                A11yAction::Focus if self.focusable_menu() => A11yResult::Handled,
                A11yAction::Cancel => self.cancel_menu_a11y(),
                _ => A11yResult::Unsupported,
            };
        }
        let Some(path) = self.a11y_targets.borrow().get(&id).cloned() else {
            return A11yResult::Unsupported;
        };
        let Some(entry) = entry_at(&self.spec, &path).cloned() else {
            return A11yResult::Unsupported;
        };
        let depth = path.len().saturating_sub(1);
        if !is_selectable_at(&entry, depth) {
            return A11yResult::Rejected;
        }
        self.run_item_a11y(path, &entry, action)
    }

    fn cancel_menu_a11y(&mut self) -> A11yResult {
        if self.active_path.len() > 1 {
            let _ = self.active_path.pop();
            self.scroll_to_active = true;
            return A11yResult::Handled;
        }
        if self.modal_popup.get() {
            self.close_requested = true;
            return A11yResult::Handled;
        }
        A11yResult::Unsupported
    }

    fn run_item_a11y(
        &mut self,
        path: Vec<usize>,
        entry: &MenuEntry,
        action: A11yAction,
    ) -> A11yResult {
        match action {
            A11yAction::Focus => {
                self.active_path = path;
                self.scroll_to_active = true;
                A11yResult::Handled
            }
            A11yAction::Expand => self.expand_path_a11y(path, entry),
            A11yAction::Collapse => {
                if self.active_path.starts_with(&path) && self.active_path.len() > path.len() {
                    self.active_path.truncate(path.len());
                    self.scroll_to_active = true;
                    return A11yResult::Handled;
                }
                A11yResult::Unsupported
            }
            A11yAction::Press | A11yAction::Toggle | A11yAction::Select => {
                self.activate_from_a11y(path, entry)
            }
            _ => A11yResult::Unsupported,
        }
    }

    fn expand_path_a11y(&mut self, mut path: Vec<usize>, entry: &MenuEntry) -> A11yResult {
        let MenuEntry::Submenu { spec, .. } = entry else {
            return A11yResult::Unsupported;
        };
        if path.len() >= MAX_SUBMENU_DEPTH {
            return A11yResult::Unsupported;
        }
        let Some(first) = first_selectable_at(spec, path.len()) else {
            return A11yResult::Unsupported;
        };
        path.push(first);
        self.active_path = path;
        self.scroll_to_active = true;
        A11yResult::Handled
    }

    fn activate_from_a11y(&mut self, path: Vec<usize>, entry: &MenuEntry) -> A11yResult {
        self.active_path = path;
        self.scroll_to_active = true;
        if let MenuEntry::Submenu { .. } = entry {
            let p = self.active_path.clone();
            return self.expand_path_a11y(p, entry);
        }
        let Some(cmd_id) = entry_command_id(entry) else {
            return A11yResult::Unsupported;
        };
        let cmd = MenuCommandOut {
            opener: self.opener,
            command_id: cmd_id,
        };
        self.last_command = Some(cmd);
        self.close_requested = true;
        self.run_command_cb_a11y(cmd);
        A11yResult::Handled
    }

    fn run_command_cb_a11y(&mut self, cmd: MenuCommandOut) {
        let Some(mut cb) = self.on_command.take() else {
            return;
        };
        let (entry, theme) = (Entry::of(0, self), self.last_theme);
        let res = catch_unwind(AssertUnwindSafe(|| {
            run_with_action_cx(entry, theme, |cx| cb(self, cmd, cx))
        }));
        self.on_command = Some(cb);
        match res {
            Ok(out) => {
                self.pending_effects
                    .extend(out.effects.into_iter().map(|t| t.effect));
                self.pending_a11y.extend(out.a11y_events);
                if let Some(req) = out.callbacks.last().map(|r| r.0) {
                    self.pending_focus = Some(req);
                }
            }
            Err(payload) => resume_unwind(payload),
        }
    }
}

pub(super) fn is_selectable_at(entry: &MenuEntry, depth: usize) -> bool {
    match entry {
        MenuEntry::Item { enabled, .. }
        | MenuEntry::CheckItem { enabled, .. }
        | MenuEntry::RadioItem { enabled, .. } => *enabled,
        MenuEntry::Separator => false,
        MenuEntry::Submenu { spec, .. } => {
            depth + 1 < MAX_SUBMENU_DEPTH && first_selectable_at(spec, depth + 1).is_some()
        }
    }
}

pub(super) fn first_selectable_at(spec: &MenuSpec, depth: usize) -> Option<usize> {
    spec.items.iter().position(|e| is_selectable_at(e, depth))
}

pub(super) fn find_shortcut_entry(
    spec: &MenuSpec,
    depth: usize,
    key: Key,
    mods: Mods,
) -> Option<MenuEntry> {
    if depth >= MAX_SUBMENU_DEPTH || !shortcut_is_reachable(key, mods) {
        return None;
    }
    for entry in &spec.items {
        if matches_shortcut(entry, key, mods) {
            return Some(entry.clone());
        }
        if let MenuEntry::Submenu { spec: sub, .. } = entry {
            if let Some(found) = find_shortcut_entry(sub, depth + 1, key, mods) {
                return Some(found);
            }
        }
    }
    None
}

fn matches_shortcut(entry: &MenuEntry, key: Key, mods: Mods) -> bool {
    let (enabled, bound) = match *entry {
        MenuEntry::Item { enabled, key, .. }
        | MenuEntry::CheckItem { enabled, key, .. }
        | MenuEntry::RadioItem { enabled, key, .. } => (enabled, key),
        MenuEntry::Separator | MenuEntry::Submenu { .. } => return false,
    };
    let Some((bkey, bmods)) = bound else {
        return false;
    };
    enabled && bmods == mods && keys_match(bkey, key)
}

pub(super) fn menu_key(key: Key) -> Key {
    match key {
        Key::Char(' ') => Key::Space,
        other => other,
    }
}

fn keys_match(a: Key, b: Key) -> bool {
    let (a, b) = (menu_key(a), menu_key(b));
    match (a, b) {
        (Key::Char(ca), Key::Char(cb)) => ca.eq_ignore_ascii_case(&cb),
        _ => a == b,
    }
}

pub(super) fn entry_at<'a>(spec: &'a MenuSpec, path: &[usize]) -> Option<&'a MenuEntry> {
    let (&idx, rest) = path.split_first()?;
    let entry = spec.items.get(idx)?;
    if rest.is_empty() {
        Some(entry)
    } else if let MenuEntry::Submenu { spec: sub, .. } = entry {
        entry_at(sub, rest)
    } else {
        None
    }
}

pub(super) fn spec_at<'a>(spec: &'a MenuSpec, prefix: &[usize]) -> Option<&'a MenuSpec> {
    let mut cur = spec;
    for &idx in prefix {
        let MenuEntry::Submenu { spec: sub, .. } = cur.items.get(idx)? else {
            return None;
        };
        cur = sub;
    }
    Some(cur)
}

pub(super) fn entry_command_id(entry: &MenuEntry) -> Option<u32> {
    match *entry {
        MenuEntry::Item { id, enabled, .. }
        | MenuEntry::CheckItem { id, enabled, .. }
        | MenuEntry::RadioItem { id, enabled, .. }
            if enabled =>
        {
            Some(id)
        }
        _ => None,
    }
}
