//! Regression tests proving that `SecureKeyTracker` lets the repeat and the release of a secure
//! press dispatch only in the field it went down in, while focus never moved, and only with the
//! Command and Control the press held.

use common::role_node::{snap_for, snap_of};
use ofw_mac::secure_keys::SecureKeyTracker;
use ofw_ui::{Event, Key, Mods, Role, States};

mod common;

fn editable() -> States {
    States::FOCUSABLE | States::EDITABLE
}

fn key_ev(key: Key, mods: Mods, down: bool) -> Event {
    Event::Key { key, mods, down }
}

#[test]
fn secure_key_tracker_blocks_key_up_after_focus_role_or_modifier_change() {
    let (_, sec_snap) = snap_for(Role::SecureTextField, editable());
    let (_, plain_snap) = snap_for(Role::TextField, editable());
    let down = key_ev(Key::Char('a'), Mods::NONE, true);
    let up = key_ev(Key::Char('a'), Mods::NONE, false);
    let ctrl = Mods {
        ctrl: true,
        ..Mods::NONE
    };
    let up_ctrl = key_ev(Key::Char('a'), ctrl, false);
    let mut tracker = SecureKeyTracker::new();
    tracker.record_key_down(0, &sec_snap, Some(&down), 0);
    assert!(tracker.allow_key_up(0, &sec_snap, &up, 0));
    tracker.record_key_down(0, &sec_snap, Some(&down), 0);
    assert!(!tracker.allow_key_up(0, &plain_snap, &up, 0));
    tracker.record_key_down(0, &sec_snap, Some(&down), 0);
    assert!(!tracker.allow_key_up(0, &sec_snap, &up_ctrl, 0));
    // A remounted secure widget can reuse the node id; the moved focus count still drops it.
    tracker.record_key_down(0, &sec_snap, Some(&down), 0);
    assert!(!tracker.allow_key_up(0, &sec_snap, &up, 2));
    tracker.record_key_down(0, &sec_snap, Some(&down), 2);
    tracker.clear();
    assert!(tracker.allow_key_up(0, &plain_snap, &up, 2));
}

#[test]
fn secure_shortcut_release_reaches_the_field_it_went_down_in() {
    let (_, sec_snap) = snap_for(Role::SecureTextField, editable());
    let ctrl = Mods {
        ctrl: true,
        ..Mods::NONE
    };
    let down = key_ev(Key::Char('k'), ctrl, true);
    let up = |mods| key_ev(Key::Char('k'), mods, false);
    let mut tracker = SecureKeyTracker::new();
    tracker.record_key_down(40, &sec_snap, Some(&down), 0);
    assert!(tracker.allow_key_up(40, &sec_snap, &up(ctrl), 0));
    // Control can come up first; the release then carries no modifier.
    tracker.record_key_down(40, &sec_snap, Some(&down), 0);
    assert!(tracker.allow_key_up(40, &sec_snap, &up(Mods::NONE), 0));
    // An added Command or a focus move still drops the release.
    tracker.record_key_down(40, &sec_snap, Some(&down), 0);
    assert!(!tracker.allow_key_up(40, &sec_snap, &up(Mods { cmd: true, ..ctrl }), 0));
    tracker.record_key_down(40, &sec_snap, Some(&down), 0);
    assert!(!tracker.allow_key_up(40, &sec_snap, &up(ctrl), 1));
}

#[test]
fn secure_key_repeat_on_plain_focus_preserves_tracking_and_blocks_key_up() {
    let (_, sec_snap) = snap_for(Role::SecureTextField, editable());
    let (_, plain_snap) = snap_for(Role::TextField, editable());
    let down = key_ev(Key::Char('a'), Mods::NONE, true);
    let up = key_ev(Key::Char('a'), Mods::NONE, false);
    let mut tracker = SecureKeyTracker::new();
    assert!(tracker.record_key_down_repeat(0, &sec_snap, Some(&down), false, 0));
    assert!(!tracker.record_key_down_repeat(0, &plain_snap, Some(&down), true, 1));
    assert!(!tracker.allow_key_up(0, &plain_snap, &up, 1));
    assert!(tracker.record_key_down_repeat(0, &plain_snap, Some(&down), false, 1));
}

#[test]
fn fresh_secure_press_replaces_a_stale_origin() {
    let (_, first) = snap_for(Role::SecureTextField, editable());
    let (_, second) = snap_for(Role::SecureTextField, editable());
    let down = key_ev(Key::Char('a'), Mods::NONE, true);
    let up = key_ev(Key::Char('a'), Mods::NONE, false);
    let mut tracker = SecureKeyTracker::new();
    // A Command chord swallowed the first release, so the first field's entry is stale.
    tracker.record_key_down(0, &first, Some(&down), 0);
    tracker.record_key_down(0, &second, Some(&down), 0);
    assert!(tracker.allow_key_up(0, &second, &up, 0));
}

#[test]
fn secure_key_repeat_keeps_the_modifiers_of_its_press() {
    let (_, sec) = snap_for(Role::SecureTextField, editable());
    let ctrl = Mods {
        ctrl: true,
        ..Mods::NONE
    };
    let cmd = Mods {
        cmd: true,
        ..Mods::NONE
    };
    let k = |mods| key_ev(Key::Char('k'), mods, true);
    let mut tracker = SecureKeyTracker::new();
    // A plain press repeats plain, and an added Control or Command never makes it a shortcut.
    assert!(tracker.record_key_down_repeat(40, &sec, Some(&k(Mods::NONE)), false, 0));
    assert!(tracker.record_key_down_repeat(40, &sec, Some(&k(Mods::NONE)), true, 0));
    assert!(!tracker.record_key_down_repeat(40, &sec, Some(&k(ctrl)), true, 0));
    assert!(!tracker.record_key_down_repeat(40, &sec, Some(&k(cmd)), true, 0));
    // A shortcut repeats as itself, and a lifted Control never makes it typing.
    assert!(tracker.record_key_down_repeat(40, &sec, Some(&k(ctrl)), false, 0));
    assert!(tracker.record_key_down_repeat(40, &sec, Some(&k(ctrl)), true, 0));
    assert!(!tracker.record_key_down_repeat(40, &sec, Some(&k(Mods::NONE)), true, 0));
}

#[test]
fn secure_key_release_checks_the_role_and_the_field_apart() {
    let (id, sec) = snap_for(Role::SecureTextField, editable());
    let turned_plain = snap_of(id, Role::TextField, editable());
    let (_, other_secure) = snap_for(Role::SecureTextField, editable());
    let down = key_ev(Key::Char('a'), Mods::NONE, true);
    let up = key_ev(Key::Char('a'), Mods::NONE, false);
    let mut tracker = SecureKeyTracker::new();
    // Focus never moves, so only the role changes here, and only the field below.
    tracker.record_key_down(0, &sec, Some(&down), 0);
    assert!(!tracker.allow_key_up(0, &turned_plain, &up, 0));
    tracker.record_key_down(0, &sec, Some(&down), 0);
    assert!(!tracker.allow_key_up(0, &other_secure, &up, 0));
    tracker.record_key_down(0, &sec, Some(&down), 0);
    assert!(tracker.allow_key_up(0, &sec, &up, 0));
}
