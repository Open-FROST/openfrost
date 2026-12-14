//! Regression tests for Commit 2 security hardening (wiping, pasteboard and Carbon).

use std::cell::Cell;

use common::role_node::snap_for;
use ofw_mac::secure::{filter_direct_batch, CarbonHost, SecureInputState, CARBON_NO_ERR};
use ofw_mac::secure_keys::{can_paste_into_snapshot, read_paste_guarded};
use ofw_mac::text_input::{drive_batch, EventBatch, TextInputHost};
use ofw_ui::{A11ySnapshot, Event, Handled, Key, Mods, NodeId, Role, States};

mod common;

struct WipeHost {
    snap: A11ySnapshot,
    mut_calls: usize,
    saw_text: usize,
}

impl TextInputHost for WipeHost {
    fn snapshot(&self) -> A11ySnapshot {
        self.snap.clone()
    }
    fn focus(&self) -> Option<NodeId> {
        self.snap.focus
    }
    fn focus_changes(&self) -> u64 {
        0
    }
    fn dispatch(&mut self, _ev: Event) -> Handled {
        panic!("EventBatch::deliver must call dispatch_mut, not dispatch")
    }
    fn dispatch_mut(&mut self, ev: &mut Event) -> Handled {
        self.mut_calls += 1;
        if matches!(ev, Event::Text(_) | Event::Paste(_)) {
            self.saw_text += 1;
        }
        Handled::Yes
    }
    fn deliver_to_mut(&mut self, _id: NodeId, _ev: &mut Event) -> Handled {
        Handled::No
    }
    fn cancel_composition(&mut self, _owner: NodeId) {}
}

#[test]
fn event_batch_routes_through_dispatch_mut_and_skips_suppressed_text() {
    let (id, snap) = snap_for(Role::SecureTextField, States::FOCUSABLE | States::EDITABLE);
    let mut host = WipeHost {
        snap,
        mut_calls: 0,
        saw_text: 0,
    };
    let key = Event::Key {
        key: Key::Char('p'),
        mods: Mods::NONE,
        down: true,
    };
    drive_batch(
        &mut host,
        EventBatch::secure(Some(id), vec![key, Event::Text("secret".into())]),
    );
    assert_eq!(host.mut_calls, 1);
    assert_eq!(host.saw_text, 0);
}

fn key_ev(key: Key, mods: Mods, down: bool) -> Event {
    Event::Key { key, mods, down }
}

#[test]
fn paste_guard_blocks_ineligible_targets() {
    let ed = States::FOCUSABLE | States::EDITABLE;
    let (_, plain) = snap_for(Role::TextField, ed);
    let mut locked = plain.clone();
    locked.locked = true;
    assert!(can_paste_into_snapshot(&plain) && !can_paste_into_snapshot(&locked));
    assert!(!can_paste_into_snapshot(
        &snap_for(Role::SecureTextField, ed).1
    ));
    assert!(!can_paste_into_snapshot(
        &snap_for(Role::TextField, ed | States::READ_ONLY).1
    ));
    assert!(!can_paste_into_snapshot(
        &snap_for(Role::TextField, ed | States::DISABLED).1
    ));
}

#[test]
fn paste_guard_skips_read_when_denied_and_wipes_on_token_change() {
    let mut reads = 0usize;
    let denied = read_paste_guarded(
        || None::<u64>,
        || {
            reads += 1;
            Ok(Some("c".into()))
        },
    );
    assert!(denied.is_none() && reads == 0);
    let token = Cell::new(1u64);
    let shifted = read_paste_guarded(
        || Some(token.get()),
        || {
            token.set(2);
            Ok(Some("s".into()))
        },
    );
    assert!(shifted.is_none());
}

struct FlakyCarbon {
    enable_err: i32,
    disable_err: i32,
    enables: usize,
    disables: usize,
}

impl CarbonHost for FlakyCarbon {
    fn enable_secure_input(&mut self) -> i32 {
        self.enables += 1;
        self.enable_err
    }
    fn disable_secure_input(&mut self) -> i32 {
        self.disables += 1;
        self.disable_err
    }
}

#[test]
fn secure_input_gates_direct_typing_on_enable_failure_and_retries_disable() {
    let mut state = SecureInputState::with_app_active(false);
    assert!(!state.is_app_active());
    state.set_app_active(true);
    state.set_window_key(true);
    state.set_secure_focus(true);
    let mut carbon = FlakyCarbon {
        enable_err: -50,
        disable_err: -50,
        enables: 0,
        disables: 0,
    };
    state.reconcile(&mut carbon);
    assert!(!state.allows_secure_typing());
    let char_ev = key_ev(Key::Char('x'), Mods::NONE, true);
    let tab_ev = key_ev(Key::Tab, Mods::NONE, true);
    assert!(filter_direct_batch(&state, EventBatch::secure(None, vec![char_ev])).is_none());
    assert!(filter_direct_batch(&state, EventBatch::secure(None, vec![tab_ev])).is_some());
    carbon.enable_err = CARBON_NO_ERR;
    state.reconcile(&mut carbon);
    assert!(state.allows_secure_typing());
    state.close_window();
    state.reconcile(&mut carbon);
    assert!(state.needs_disable());
    carbon.disable_err = CARBON_NO_ERR;
    state.reconcile(&mut carbon);
    assert!(!state.needs_disable() && carbon.disables == 2);
}
