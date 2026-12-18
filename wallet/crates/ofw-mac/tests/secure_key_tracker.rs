//! Regression tests proving that `SecureKeyTracker` decides admission once, at the press, and lets
//! the repeat and the release of an admitted secure press dispatch only in the field it went down
//! in, while focus never moved, and only with the Command and Control the press held.

use common::role_node::{snap_for, snap_of};
use ofw_mac::secure_keys::{KeyFollow, SecureKeyTracker};
use ofw_ui::{A11ySnapshot, Mods, Role, States};

mod common;

const CTRL: Mods = Mods {
    ctrl: true,
    ..Mods::NONE
};
const CMD: Mods = Mods {
    cmd: true,
    ..Mods::NONE
};

fn editable() -> States {
    States::FOCUSABLE | States::EDITABLE
}

/// `press` admits a fresh press of `code` that the secure typing filter let through.
fn press(t: &mut SecureKeyTracker, code: u16, snap: &A11ySnapshot, mods: Mods, at: u64) -> bool {
    t.admit_press(code, snap, mods, true, at)
}

fn repeat(t: &mut SecureKeyTracker, code: u16, snap: &A11ySnapshot, mods: Mods, at: u64) -> bool {
    t.follow(code, KeyFollow::Repeat, snap, mods, at)
}

fn release(t: &mut SecureKeyTracker, code: u16, snap: &A11ySnapshot, mods: Mods, at: u64) -> bool {
    t.follow(code, KeyFollow::Release, snap, mods, at)
}

#[test]
fn secure_key_tracker_blocks_key_up_after_focus_role_or_modifier_change() {
    let (_, sec) = snap_for(Role::SecureTextField, editable());
    let (_, plain) = snap_for(Role::TextField, editable());
    let mut t = SecureKeyTracker::new();
    press(&mut t, 0, &sec, Mods::NONE, 0);
    assert!(release(&mut t, 0, &sec, Mods::NONE, 0));
    press(&mut t, 0, &sec, Mods::NONE, 0);
    assert!(!release(&mut t, 0, &plain, Mods::NONE, 0));
    press(&mut t, 0, &sec, Mods::NONE, 0);
    assert!(!release(&mut t, 0, &sec, CTRL, 0));
    // A remounted secure widget can reuse the node id; the moved focus count still drops it.
    press(&mut t, 0, &sec, Mods::NONE, 0);
    assert!(!release(&mut t, 0, &sec, Mods::NONE, 2));
    press(&mut t, 0, &sec, Mods::NONE, 2);
    t.clear();
    assert!(release(&mut t, 0, &plain, Mods::NONE, 2));
}

#[test]
fn secure_shortcut_release_reaches_the_field_it_went_down_in() {
    let (_, sec) = snap_for(Role::SecureTextField, editable());
    let mut t = SecureKeyTracker::new();
    press(&mut t, 40, &sec, CTRL, 0);
    assert!(release(&mut t, 40, &sec, CTRL, 0));
    // Control can come up first; the release then carries no modifier.
    press(&mut t, 40, &sec, CTRL, 0);
    assert!(release(&mut t, 40, &sec, Mods::NONE, 0));
    // An added Command or a focus move still drops the release.
    press(&mut t, 40, &sec, CTRL, 0);
    assert!(!release(&mut t, 40, &sec, Mods { cmd: true, ..CTRL }, 0));
    press(&mut t, 40, &sec, CTRL, 0);
    assert!(!release(&mut t, 40, &sec, CTRL, 1));
}

#[test]
fn secure_key_repeat_on_plain_focus_preserves_tracking_and_blocks_key_up() {
    let (_, sec) = snap_for(Role::SecureTextField, editable());
    let (_, plain) = snap_for(Role::TextField, editable());
    let mut t = SecureKeyTracker::new();
    assert!(press(&mut t, 0, &sec, Mods::NONE, 0));
    assert!(!repeat(&mut t, 0, &plain, Mods::NONE, 1));
    assert!(!release(&mut t, 0, &plain, Mods::NONE, 1));
    assert!(press(&mut t, 0, &plain, Mods::NONE, 1));
}

#[test]
fn fresh_secure_press_replaces_a_stale_origin() {
    let (_, first) = snap_for(Role::SecureTextField, editable());
    let (_, second) = snap_for(Role::SecureTextField, editable());
    let mut t = SecureKeyTracker::new();
    // A Command chord swallowed the first release, so the first field's entry is stale.
    press(&mut t, 0, &first, Mods::NONE, 0);
    press(&mut t, 0, &second, Mods::NONE, 0);
    assert!(release(&mut t, 0, &second, Mods::NONE, 0));
}

#[test]
fn secure_key_repeat_keeps_the_modifiers_of_its_press() {
    let (_, sec) = snap_for(Role::SecureTextField, editable());
    let mut t = SecureKeyTracker::new();
    // A plain press repeats plain, and an added Control or Command never makes it a shortcut.
    assert!(press(&mut t, 40, &sec, Mods::NONE, 0));
    assert!(repeat(&mut t, 40, &sec, Mods::NONE, 0));
    assert!(!repeat(&mut t, 40, &sec, CTRL, 0));
    assert!(!repeat(&mut t, 40, &sec, CMD, 0));
    // A shortcut repeats as itself, and a lifted Control never makes it typing.
    assert!(press(&mut t, 40, &sec, CTRL, 0));
    assert!(repeat(&mut t, 40, &sec, CTRL, 0));
    assert!(!repeat(&mut t, 40, &sec, Mods::NONE, 0));
}

#[test]
fn secure_key_release_checks_the_role_and_the_field_apart() {
    let (id, sec) = snap_for(Role::SecureTextField, editable());
    let turned_plain = snap_of(id, Role::TextField, editable());
    let (_, other_secure) = snap_for(Role::SecureTextField, editable());
    let mut t = SecureKeyTracker::new();
    // Focus never moves, so only the role changes here, and only the field below.
    press(&mut t, 0, &sec, Mods::NONE, 0);
    assert!(!release(&mut t, 0, &turned_plain, Mods::NONE, 0));
    press(&mut t, 0, &sec, Mods::NONE, 0);
    assert!(!release(&mut t, 0, &other_secure, Mods::NONE, 0));
    press(&mut t, 0, &sec, Mods::NONE, 0);
    assert!(release(&mut t, 0, &sec, Mods::NONE, 0));
}

#[test]
fn a_refused_secure_press_neither_repeats_nor_releases() {
    let (_, sec) = snap_for(Role::SecureTextField, editable());
    let mut t = SecureKeyTracker::new();
    assert!(!t.admit_press(0, &sec, Mods::NONE, false, 0));
    assert!(!repeat(&mut t, 0, &sec, Mods::NONE, 0));
    assert!(!release(&mut t, 0, &sec, Mods::NONE, 0));
    // The release ended it, so a fresh admitted press repeats and releases.
    assert!(press(&mut t, 0, &sec, Mods::NONE, 0));
    assert!(repeat(&mut t, 0, &sec, Mods::NONE, 0));
    assert!(release(&mut t, 0, &sec, Mods::NONE, 0));
    // A fresh admitted press also replaces a refused one still held.
    assert!(!t.admit_press(0, &sec, Mods::NONE, false, 0));
    assert!(press(&mut t, 0, &sec, Mods::NONE, 0));
    assert!(release(&mut t, 0, &sec, Mods::NONE, 0));
}
