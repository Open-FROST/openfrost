//! This module tracks physically pressed secure keys and validates paste preconditions.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use ofw_ui::{A11ySnapshot, Event, Key, NodeId, Role, States};

use crate::a11y::tree::in_modal_scope;
use crate::effects::is_secure_focus;
use crate::wipe::WipeString;

/// `SecureKeyTracker` remembers physical `keyCode` presses started under secure focus so their
/// releases cannot leak to a different widget or ancestor after focus or modifier changes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SecureKeyTracker {
    pressed: BTreeMap<u16, Option<NodeId>>,
}

impl SecureKeyTracker {
    /// `new` creates an empty tracker with no held secure keys.
    pub const fn new() -> SecureKeyTracker {
        SecureKeyTracker {
            pressed: BTreeMap::new(),
        }
    }

    /// `record_key_down` records `key_code` when pressed under secure focus, or clears any prior
    /// entry when pressed on a plain field.
    pub fn record_key_down(&mut self, key_code: u16, snapshot: &A11ySnapshot, ev: Option<&Event>) {
        if !is_secure_focus(snapshot) {
            self.pressed.remove(&key_code);
            return;
        }
        let is_shortcut = matches!(
            ev,
            Some(Event::Key { mods, .. }) if mods.cmd || mods.ctrl
        );
        if is_shortcut {
            self.pressed.remove(&key_code);
        } else {
            self.pressed.entry(key_code).or_insert(snapshot.focus);
        }
    }

    /// `allow_key_up` consumes any secure-press tracking for `key_code` and reports whether `ev`
    /// may dispatch. Releases after focus shift, role change or added Command/Control are dropped.
    pub fn allow_key_up(&mut self, key_code: u16, snapshot: &A11ySnapshot, ev: &Event) -> bool {
        let Some(origin) = self.pressed.remove(&key_code) else {
            return true;
        };
        if !is_secure_focus(snapshot) || snapshot.focus != origin {
            return false;
        }
        match ev {
            Event::Key {
                key: Key::Char(_) | Key::Space,
                mods,
                down: false,
            } => !mods.cmd && !mods.ctrl,
            Event::Key {
                mods, down: false, ..
            } => !mods.cmd && !mods.ctrl,
            _ => false,
        }
    }

    /// `clear` forgets all held secure presses on window blur, deactivation, close or recovery.
    pub fn clear(&mut self) {
        self.pressed.clear();
    }
}

/// `can_paste_into_snapshot` reports whether the focused node in `snapshot` is unlocked, inside
/// any active modal scope, editable, enabled, accessible and willing to accept a pasteboard read.
///
/// `Role::SecureTextField` stays fail-closed here because `ofw-ui` does not currently publish a
/// paste opt-in flag on [`ofw_ui::A11yNode`].
pub fn can_paste_into_snapshot(snapshot: &A11ySnapshot) -> bool {
    if snapshot.locked {
        return false;
    }
    let Some(node) = snapshot.focus.and_then(|id| snapshot.node(id)) else {
        return false;
    };
    if node.role == Role::SecureTextField || !in_modal_scope(snapshot, node.id) {
        return false;
    }
    node.states.contains(States::EDITABLE)
        && !node.states.contains(States::DISABLED)
        && !node.states.contains(States::READ_ONLY)
        && !node.states.contains(States::INACCESSIBLE)
}

/// `read_paste_guarded` validates eligibility before calling `read`, revalidates the returned
/// token after `read`, and wipes the read string on any state change.
pub fn read_paste_guarded<T: PartialEq>(
    mut check: impl FnMut() -> Option<T>,
    read: impl FnOnce() -> Option<String>,
) -> Option<String> {
    let before = check()?;
    let mut text = WipeString::new(read()?);
    if check().as_ref() != Some(&before) {
        return None;
    }
    Some(text.take())
}
