//! This module handles accessibility actions and entry path lookups for [`super::Menu`].

use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};

use super::{Menu, MenuCommandOut};
use crate::access::{A11yAction, A11yResult, NodeId};
use crate::action_scope::run_with_action_cx;
use crate::event::{MenuEntry, MenuSpec};
use crate::event_cx::Entry;

pub(super) const MAX_SUBMENU_DEPTH: usize = 8;

impl Menu {
    pub(super) fn perform_menu_a11y(&mut self, id: NodeId, action: A11yAction) -> A11yResult {
        if id == self.id {
            return match action {
                A11yAction::Focus if self.has_selectable() => A11yResult::Handled,
                A11yAction::Cancel => {
                    if self.active_path.len() > 1 {
                        let _ = self.active_path.pop();
                    } else {
                        self.close_requested = true;
                    }
                    A11yResult::Handled
                }
                _ => A11yResult::Unsupported,
            };
        }
        let Some(path) = self.a11y_targets.borrow().get(&id).cloned() else {
            return A11yResult::Unsupported;
        };
        let Some(entry) = entry_at(&self.spec, &path).cloned() else {
            return A11yResult::Unsupported;
        };
        if !is_selectable(&entry) {
            return A11yResult::Rejected;
        }
        self.run_item_a11y(path, &entry, action)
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
                A11yResult::Handled
            }
            A11yAction::Expand => self.expand_path_a11y(path, entry),
            A11yAction::Collapse => {
                if self.active_path.starts_with(&path) && self.active_path.len() > path.len() {
                    self.active_path.truncate(path.len());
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
        let Some(first) = first_selectable(spec) else {
            return A11yResult::Unsupported;
        };
        path.push(first);
        self.active_path = path;
        A11yResult::Handled
    }

    fn activate_from_a11y(&mut self, path: Vec<usize>, entry: &MenuEntry) -> A11yResult {
        self.active_path = path;
        if let MenuEntry::Submenu { spec, .. } = entry {
            if self.active_path.len() < MAX_SUBMENU_DEPTH {
                if let Some(first) = first_selectable(spec) {
                    self.active_path.push(first);
                }
            }
            return A11yResult::Handled;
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
                if let Some(req) = out.focus_request {
                    self.pending_focus = Some(req);
                }
            }
            Err(payload) => resume_unwind(payload),
        }
    }
}

pub(super) fn is_selectable(entry: &MenuEntry) -> bool {
    match entry {
        MenuEntry::Item { enabled, .. }
        | MenuEntry::CheckItem { enabled, .. }
        | MenuEntry::RadioItem { enabled, .. } => *enabled,
        MenuEntry::Separator => false,
        MenuEntry::Submenu { spec, .. } => first_selectable(spec).is_some(),
    }
}

pub(super) fn first_selectable(spec: &MenuSpec) -> Option<usize> {
    spec.items.iter().position(is_selectable)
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
