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

    /// `invalidate_held_keys` advances the focus generation when the window resigns key status,
    /// the app deactivates or panic recovery runs. Held keys stay tracked until `keyUp:`, so none
    /// repeats or releases afterwards, wherever focus then rests.
    pub fn invalidate_held_keys(&mut self) {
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
    /// while it follows its press, as [`SecureKeyTracker::allow_key_up`] says, and holds the same
    /// Command and Control as the press, so it neither turns typing into a shortcut nor the other
    /// way round. Otherwise it never dispatches, wherever focus now rests, and keeps its
    /// secure-origin entry until `keyUp:`. A repeat with no tracked press, as of a key that went
    /// down in a plain field, never dispatches while focus is secure, and it records nothing.
    pub fn record_key_down_repeat(
        &mut self,
        key_code: u16,
        snapshot: &A11ySnapshot,
        ev: Option<&Event>,
        is_repeat: bool,
        focus_changes: u64,
    ) -> bool {
        self.note_focus_changes(focus_changes);
        let mods = match ev {
            Some(Event::Key { mods, .. }) => *mods,
            _ => Mods::NONE,
        };
        if is_repeat {
            return self.allow_repeat(key_code, snapshot, mods);
        }
        if is_secure_focus(snapshot) {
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

    /// `allow_repeat` reports whether an auto-repeat of `key_code` holding `mods` may dispatch,
    /// recording nothing.
    fn allow_repeat(&self, key_code: u16, snapshot: &A11ySnapshot, mods: Mods) -> bool {
        match self.pressed.get(&key_code) {
            Some(press) => {
                self.follows(press, snapshot, mods) && !adds_shortcut_mods(mods, press.mods)
            }
            None => !is_secure_focus(snapshot),
        }
    }

    /// `allow_key_up` consumes any secure-press tracking for `key_code` and reports whether `ev`
    /// may dispatch. A repeat and a release follow their press only in the secure field where the
    /// key went down, while focus never moved, and with no Command or Control the press did not
    /// hold. A release may lack a modifier the press held, since the user can lift it first. A
    /// release with no tracked press never dispatches while focus is secure.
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
        match ev {
            Event::Key {
                mods, down: false, ..
            } => self.follows(&press, snapshot, *mods),
            _ => false,
        }
    }

    /// `press_mods` gives the modifiers the tracked press of `key_code` held, if one is tracked.
    pub fn press_mods(&self, key_code: u16) -> Option<Mods> {
        self.pressed.get(&key_code).map(|press| press.mods)
    }

    /// `follows` reports whether a later event of `press` holding `mods` stays in the secure field
    /// and the focus generation of the press and adds no Command or Control to it.
    fn follows(&self, press: &SecurePress, snapshot: &A11ySnapshot, mods: Mods) -> bool {
        press.generation == self.generation
            && press.origin == snapshot.focus
            && is_secure_focus(snapshot)
            && !adds_shortcut_mods(press.mods, mods)
    }

    /// `clear` forgets all held secure presses on window close. Blur and panic recovery keep them,
    /// so a key held across either still has its auto-repeat and release dropped afterwards.
    pub fn clear(&mut self) {
        self.pressed.clear();
    }
}

/// `adds_shortcut_mods` reports whether `now` holds a Command or Control that `then` lacks.
fn adds_shortcut_mods(then: Mods, now: Mods) -> bool {
    (now.cmd && !then.cmd) || (now.ctrl && !then.ctrl)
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

/// `PasteReadFailed` reports that the pasteboard held text that could not be read, such as text
/// past the copy cap or with an unpaired UTF-16 surrogate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PasteReadFailed;

/// `read_paste_guarded` validates eligibility before calling `read`, revalidates the returned
/// token after `read`, and wipes the read string on any state change. A pasteboard with no text
/// reads as empty text, so an eligible paste still reaches the Edit command and its commit. A
/// failed read refuses the paste, so the command and its commit never run.
pub fn read_paste_guarded<T: PartialEq>(
    mut check: impl FnMut() -> Option<T>,
    read: impl FnOnce() -> Result<Option<String>, PasteReadFailed>,
) -> Option<String> {
    let before = check()?;
    let mut text = WipeString::new(read().ok()?.unwrap_or_default());
    if check().as_ref() != Some(&before) {
        return None;
    }
    Some(text.take())
}
