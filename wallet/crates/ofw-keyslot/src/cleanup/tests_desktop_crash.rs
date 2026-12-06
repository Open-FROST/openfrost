//! Every-call crash sweeps on desktop password stores with a version floor.

use crate::fakes::FakeWorld;
use crate::format::{Keyring, Platform};
use crate::open::{Inputs, MissingFloor, OpenError};
use crate::platform::state_dir_name;
use crate::store::{start, Start, Store};

use super::tests_crash_helpers::{key_hash, OpKind};
use super::tests_desktop_helpers::{
    build_desk_base, open_desk_slot, password_for_slot, run_desk_op, DeskSnap,
};

fn assert_desk_clean_and_floor(world: &FakeWorld, store: &Store) {
    let inner = world.0.borrow();
    assert_eq!(inner.states.len(), 1);
    let rec = inner
        .states
        .get(&state_dir_name(store.state_gen()))
        .expect("live state dir");
    assert!(!rec.mixed_keys);
    assert_eq!(
        rec.key_id,
        key_hash(&store.current_state_key().expect("unlocked"))
    );
    assert_eq!(
        inner.floor.get(&store.store_id()),
        Some(&store.generation())
    );
}

fn assert_removed_blocked_by_floor(world: &FakeWorld, snap: &DeskSnap, store: &Store) {
    let Some(removed) = snap.removed_slot else {
        return;
    };
    assert!(!store.slot_ids().contains(&removed));
    let old_kr = snap.old_keyring.as_ref().expect("old keyring");
    let inputs = Inputs {
        password: Some(password_for_slot(snap, removed)),
    };
    let err = world
        .with_env(true, |env| {
            Store::open(env, old_kr, removed, &inputs, MissingFloor::Refuse)
        })
        .unwrap_err();
    assert_eq!(err, OpenError::BelowFloor);
}

fn check_desk_op_invariants(world: &FakeWorld, snap: &DeskSnap, op: OpKind, store: &Store) {
    let cur_key = key_hash(&store.current_state_key().expect("unlocked"));
    assert!(store.generation() >= snap.old_gen && store.generation() <= snap.old_gen + 1);
    if op == OpKind::Add {
        assert_eq!(
            (store.state_gen(), cur_key),
            (snap.old_state_gen, snap.old_key_id)
        );
        return;
    }
    if !matches!(op, OpKind::Remove | OpKind::Replace | OpKind::Rekey) {
        return;
    }
    if store.generation() == snap.old_gen + 1 {
        assert_eq!(store.state_gen(), snap.old_gen + 1);
        assert_ne!(cur_key, snap.old_key_id);
        assert_removed_blocked_by_floor(world, snap, store);
    } else {
        assert_eq!(
            (store.state_gen(), cur_key),
            (snap.old_state_gen, snap.old_key_id)
        );
    }
}

fn check_floor_and_open_all(world: &FakeWorld, kr: &Keyring, snap: &DeskSnap, op: OpKind) -> Store {
    let floor_before = world.0.borrow().floor.get(&kr.header().store_id).copied();
    if let Some(f) = floor_before {
        assert!(
            f <= kr.header().generation,
            "floor exceeds surviving keyring"
        );
    }
    let missing = if op == OpKind::Create && floor_before.is_none() {
        MissingFloor::Accept
    } else {
        MissingFloor::Refuse
    };
    assert!(world.0.borrow().states.values().all(|r| !r.mixed_keys));
    let mut surviving = None;
    for slot in kr.slots() {
        let pwd = password_for_slot(snap, slot.id);
        surviving = Some(open_desk_slot(world, kr, slot.id, pwd, missing).0);
    }
    surviving.expect("at least one slot opens")
}

fn assert_empty_desk_root(world: &FakeWorld) {
    let inner = world.0.borrow();
    assert!(inner.states.is_empty());
    assert!(inner.volatile_temp.is_none());
    assert!(inner.floor.is_empty());
}

fn verify_desk_recovery(snap: &DeskSnap, op: OpKind, power_loss: bool) {
    let world = snap.world.snapshot();
    if power_loss {
        world.power_loss();
    } else {
        world.restart_without_power_loss();
    }
    let Start::Keyring(kr) = world
        .with_env(true, |env| start(env, Platform::Desktop))
        .expect("start desktop")
    else {
        assert_eq!(op, OpKind::Create);
        assert_empty_desk_root(&world);
        world.power_loss();
        assert_empty_desk_root(&world);
        return;
    };
    let store = check_floor_and_open_all(&world, &kr, snap, op);
    assert_desk_clean_and_floor(&world, &store);
    check_desk_op_invariants(&world, snap, op, &store);
    assert_desk_second_power_loss(&world, &store, snap);
}

fn assert_desk_second_power_loss(world: &FakeWorld, store: &Store, snap: &DeskSnap) {
    world.power_loss();
    let Start::Keyring(kr2) = world
        .with_env(true, |env| start(env, Platform::Desktop))
        .expect("start after second power loss")
    else {
        panic!("keyring vanished after cleanup");
    };
    assert_eq!(kr2, *store.keyring());
    let states: Vec<String> = world.0.borrow().states.keys().cloned().collect();
    assert_eq!(states, vec![state_dir_name(store.state_gen())]);
    assert_eq!(
        world.0.borrow().floor.get(&store.store_id()),
        Some(&store.generation())
    );
    let slot = kr2.slots()[0].id;
    let pwd = password_for_slot(snap, slot);
    let _ = open_desk_slot(world, &kr2, slot, pwd, MissingFloor::Refuse);
}

fn sweep_desktop_op(op: OpKind) {
    let base = build_desk_base();
    let (baseline, res) = run_desk_op(&base, op, None);
    res.expect("baseline desktop op");
    for k in 0..=baseline.calls.len() {
        let (snap, _) = run_desk_op(&base, op, Some(k));
        verify_desk_recovery(&snap, op, true);
        verify_desk_recovery(&snap, op, false);
    }
}

#[test]
fn desktop_crash_sweep_create() {
    sweep_desktop_op(OpKind::Create);
}

#[test]
fn desktop_crash_sweep_add() {
    sweep_desktop_op(OpKind::Add);
}

#[test]
fn desktop_crash_sweep_remove() {
    sweep_desktop_op(OpKind::Remove);
}

#[test]
fn desktop_crash_sweep_replace() {
    sweep_desktop_op(OpKind::Replace);
}

#[test]
fn desktop_crash_sweep_rekey() {
    sweep_desktop_op(OpKind::Rekey);
}
