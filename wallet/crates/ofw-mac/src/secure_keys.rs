//! This module tracks physically pressed secure keys and validates paste preconditions.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use ofw_ui::{A11ySnapshot, Mods, NodeId, Role, States};

use crate::a11y::tree::in_modal_scope;
use crate::effects::is_secure_focus;
use crate::wipe::WipeString;

/// `SecureKeyTracker` remembers physical `keyCode` presses started under secure focus, and whether
/// each was admitted, so their repeats and releases cannot leak to a different widget or ancestor
/// after focus or modifier changes, nor type a press the secure typing filter refused.
///
/// Its focus generation advances on every focus change, window blur and app deactivation. A held
/// key repeats only while the generation is the one it went down in.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SecureKeyTracker {
    pressed: BTreeMap<u16, SecurePress>,
    generation: u64,
    seen_focus_changes: u64,
}

/// `SecurePress` records where a secure press went down, the focus generation at that time, the
/// modifiers it held and whether it was admitted, so a shortcut's release still reaches the field
/// it went down in and a refused press stays refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct SecurePress {
    origin: Option<NodeId>,
    generation: u64,
    mods: Mods,
    admitted: bool,
}

/// `KeyFollow` names the later event of a press that [`SecureKeyTracker::follow`] judges.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyFollow {
    /// This variant is an AppKit auto-repeat `keyDown:` (`isARepeat`).
    Repeat,
    /// This variant is the `keyUp:` that ends the press.
    Release,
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

    /// `admit_press` decides once whether a fresh physical press holding `mods` may dispatch and
    /// records the decision on the press. Under secure focus the press is admitted when
    /// `typing_ok`, the secure typing filter's verdict on it, holds; a refused press stays tracked
    /// until `keyUp:` or a fresh press of the key, so its repeats and release drop too. Under plain
    /// focus the press forgets any entry for the key and is admitted.
    pub fn admit_press(
        &mut self,
        key_code: u16,
        snapshot: &A11ySnapshot,
        mods: Mods,
        typing_ok: bool,
        focus_changes: u64,
    ) -> bool {
        self.note_focus_changes(focus_changes);
        if !is_secure_focus(snapshot) {
            self.pressed.remove(&key_code);
            return true;
        }
        let press = SecurePress {
            origin: snapshot.focus,
            generation: self.generation,
            mods,
            admitted: typing_ok,
        };
        self.pressed.insert(key_code, press);
        typing_ok
    }

    /// `follow` reports whether a repeat or the release of `key_code` holding `mods` may dispatch.
    /// It reads the press's recorded admission, never live Carbon state: an admitted press follows
    /// only in the secure field it went down in, while focus never moved, with no Command or
    /// Control it lacked. A repeat must also keep the Command and Control the press held; a
    /// release may lack them, since the user can lift a modifier first. A release ends the
    /// tracking. With no tracked press, neither dispatches while focus is secure.
    pub fn follow(
        &mut self,
        key_code: u16,
        kind: KeyFollow,
        snapshot: &A11ySnapshot,
        mods: Mods,
        focus_changes: u64,
    ) -> bool {
        self.note_focus_changes(focus_changes);
        let press = match kind {
            KeyFollow::Repeat => self.pressed.get(&key_code).copied(),
            KeyFollow::Release => self.pressed.remove(&key_code),
        };
        let Some(press) = press else {
            return !is_secure_focus(snapshot);
        };
        let keeps_mods = kind == KeyFollow::Release || !adds_shortcut_mods(mods, press.mods);
        press.admitted && keeps_mods && self.follows(&press, snapshot, mods)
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
