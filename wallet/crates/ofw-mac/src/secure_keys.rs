//! This module tracks physically pressed secure keys and validates paste preconditions.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use ofw_ui::{A11ySnapshot, Event, Mods, NodeId, Role, States};

use crate::a11y::tree::in_modal_scope;
use crate::effects::is_secure_focus;
use crate::wipe::WipeString;

/// `SecureKeyTracker` remembers physical `keyCode` presses started under secure focus so their
/// releases cannot leak to a different widget or ancestor after focus or modifier changes.
///
/// Its focus generation advances on every focus change, window blur and app deactivation. A held
/// key repeats only while the generation is the one it went down in.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SecureKeyTracker {
    pressed: BTreeMap<u16, SecurePress>,
    generation: u64,
    seen_focus_changes: u64,
}

/// `SecurePress` records where a secure press went down, the focus generation at that time and
/// the modifiers it held, so a shortcut's release still reaches the field it went down in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct SecurePress {
    origin: Option<NodeId>,
    generation: u64,
    mods: Mods,
}

impl SecureKeyTracker {
    /// `new` creates an empty tracker with no held secure keys.
    pub const fn new() -> SecureKeyTracker {
        SecureKeyTracker {
            pressed: BTreeMap::new(),
            generation: 0,
            seen_focus_changes: 0,
        }
    }

    /// `note_blur` advances the focus generation when the window resigns key status or the app
    /// deactivates, so no key held across the switch repeats afterwards.
    pub fn note_blur(&mut self) {
        self.advance_generation();
    }

    fn advance_generation(&mut self) {
        self.generation = self.generation.wrapping_add(1);
    }

    /// `note_focus_changes` advances the focus generation when `focus_changes`, the count from
    /// [`ofw_ui::App::focus_changes`], moved since the last key event.
    fn note_focus_changes(&mut self, focus_changes: u64) {
        if focus_changes != self.seen_focus_changes {
            self.seen_focus_changes = focus_changes;
            self.advance_generation();
        }
    }

    /// `record_key_down` records `key_code` when pressed under secure focus, or clears any prior
    /// entry when pressed on a plain field.
    pub fn record_key_down(
        &mut self,
        key_code: u16,
        snapshot: &A11ySnapshot,
        ev: Option<&Event>,
        focus_changes: u64,
    ) {
        let _ = self.record_key_down_repeat(key_code, snapshot, ev, false, focus_changes);
    }

    /// `record_key_down_repeat` records a physical `keyCode` press and reports whether it may
    /// dispatch. An AppKit auto-repeat of a key that went down in a secure field dispatches only
    /// while that field still has focus and focus never moved since the press. Otherwise it never
    /// dispatches, wherever focus now rests, and keeps its secure-origin entry until `keyUp:`. A
    /// repeat with no tracked press, as of a key that went down in a plain field, never dispatches
    /// while focus is secure, and it records nothing.
    pub fn record_key_down_repeat(
        &mut self,
        key_code: u16,
        snapshot: &A11ySnapshot,
        ev: Option<&Event>,
        is_repeat: bool,
        focus_changes: u64,
    ) -> bool {
        self.note_focus_changes(focus_changes);
        if is_repeat {
            return self.allow_repeat(key_code, snapshot);
        }
        if is_secure_focus(snapshot) {
            let mods = match ev {
                Some(Event::Key { mods, .. }) => *mods,
                _ => Mods::NONE,
            };
            let press = SecurePress {
                origin: snapshot.focus,
                generation: self.generation,
                mods,
            };
            self.pressed.insert(key_code, press);
        } else {
            self.pressed.remove(&key_code);
        }
        true
    }

    /// `allow_repeat` reports whether an auto-repeat of `key_code` may dispatch, recording nothing.
    fn allow_repeat(&self, key_code: u16, snapshot: &A11ySnapshot) -> bool {
        match self.pressed.get(&key_code) {
            Some(press) => {
                press.generation == self.generation
                    && press.origin == snapshot.focus
                    && is_secure_focus(snapshot)
            }
            None => !is_secure_focus(snapshot),
        }
    }

    /// `allow_key_up` consumes any secure-press tracking for `key_code` and reports whether `ev`
    /// may dispatch. Like a repeat, a release dispatches only in the secure field where the key
    /// went down while focus never moved; one that adds Command or Control the press did not hold
    /// is dropped too. A release with no tracked press never dispatches while focus is secure.
    pub fn allow_key_up(
        &mut self,
        key_code: u16,
        snapshot: &A11ySnapshot,
        ev: &Event,
        focus_changes: u64,
    ) -> bool {
        self.note_focus_changes(focus_changes);
        let Some(press) = self.pressed.remove(&key_code) else {
            return !is_secure_focus(snapshot);
        };
        let same_focus = press.generation == self.generation && snapshot.focus == press.origin;
        if !same_focus || !is_secure_focus(snapshot) {
            return false;
        }
        matches!(
            ev,
            Event::Key {
                mods,
                down: false,
                ..
            } if (press.mods.cmd || !mods.cmd) && (press.mods.ctrl || !mods.ctrl)
        )
    }

    /// `clear` forgets all held secure presses on window close or panic recovery. Blur keeps them,
    /// so a key held across a blur still has its auto-repeat dropped after refocus.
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
/// token after `read`, and wipes the read string on any state change. A pasteboard with no text
/// reads as empty text, so an eligible paste still reaches the Edit command and its commit.
pub fn read_paste_guarded<T: PartialEq>(
    mut check: impl FnMut() -> Option<T>,
    read: impl FnOnce() -> Option<String>,
) -> Option<String> {
    let before = check()?;
    let mut text = WipeString::new(read().unwrap_or_default());
    if check().as_ref() != Some(&before) {
        return None;
    }
    Some(text.take())
}
