use crate::change::{ChangeError, Rekey};
use crate::fakes::{FakeWorld, ScriptedEntropy};
use crate::format::Platform;
use crate::open::{Inputs, MissingFloor, OpenError};
use crate::platform::state_dir_name;
use crate::store::{start, Start, Store};

use super::tests_crash_helpers::{
    assert_clean_phone_world, assert_empty_root, build_base_fixture, key_hash, open_slot, run_op,
    OpKind, OpSnap,
};

fn check_op_invariants(snap: &OpSnap, op: OpKind, store: &Store) {
    assert!(store.generation() >= snap.old_gen && store.generation() <= snap.old_gen + 1);
    if op == OpKind::Add {
        assert_eq!(store.state_gen(), snap.old_state_gen);
        assert_eq!(
            key_hash(&store.current_state_key().expect("unlocked")),
            snap.old_key_id
        );
        return;
    }
    if matches!(op, OpKind::Remove | OpKind::Replace | OpKind::Rekey) {
        if store.generation() == snap.old_gen + 1 {
            assert_eq!(store.state_gen(), snap.old_gen + 1);
            assert_ne!(
                key_hash(&store.current_state_key().expect("unlocked")),
                snap.old_key_id
            );
            assert_removed_slot_closed(snap, store);
        } else {
            assert_eq!(store.state_gen(), snap.old_state_gen);
            assert_eq!(
                key_hash(&store.current_state_key().expect("unlocked")),
                snap.old_key_id
            );
        }
    }
}

fn assert_removed_slot_closed(snap: &OpSnap, store: &Store) {
    let Some(removed) = snap.removed_slot else {
        return;
    };
    assert!(!store.slot_ids().contains(&removed));
    let err = snap
        .world
        .with_env(false, |env| {
            Store::open(
                env,
                store.keyring(),
                removed,
                &Inputs { password: None },
                MissingFloor::Refuse,
            )
        })
        .unwrap_err();
    assert_eq!(err, OpenError::SlotNotFound);
}

fn assert_survives_second_power_loss(world: &FakeWorld, store: &Store) {
    world.power_loss();
    let Start::Keyring(kr2) = world
        .with_env(false, |env| start(env, Platform::Phone))
        .expect("start after second power loss")
    else {
        panic!("keyring vanished after cleanup");
    };
    assert_eq!(kr2, *store.keyring());
    // Design 24: after cleanup exactly one state directory remains, through a later power loss.
    let states: Vec<String> = world.0.borrow().states.keys().cloned().collect();
    assert_eq!(states, vec![state_dir_name(store.state_gen())]);
    let _ = open_slot(world, &kr2, kr2.slots()[0].id);
}

fn assert_empty_through_power_loss(world: &FakeWorld) {
    assert_empty_root(world);
    world.power_loss();
    assert_empty_root(world);
}

fn verify_recovery(snap: OpSnap, op: OpKind, power_loss: bool) -> Option<u64> {
    if power_loss {
        snap.world.power_loss();
    } else {
        snap.world.restart_without_power_loss();
    }
    let Start::Keyring(kr) = snap
        .world
        .with_env(false, |env| start(env, Platform::Phone))
        .expect("start after crash")
    else {
        assert_eq!(op, OpKind::Create);
        assert_empty_through_power_loss(&snap.world);
        return None;
    };
    assert!(snap.world.0.borrow().states.values().all(|r| !r.mixed_keys));
    let mut surviving = None;
    for slot in kr.slots() {
        surviving = Some(open_slot(&snap.world, &kr, slot.id).0);
    }
    let store = surviving.expect("at least one slot opens");
    assert_clean_phone_world(&snap.world, &store);
    check_op_invariants(&snap, op, &store);
    assert_survives_second_power_loss(&snap.world, &store);
    Some(store.generation())
}

#[test]
fn crash_at_every_call_for_every_change_preserves_invariants() {
    let base = build_base_fixture();
    let ops = [
        OpKind::Create,
        OpKind::Add,
        OpKind::Remove,
        OpKind::Replace,
        OpKind::Rekey,
    ];
    for op in ops {
        let (baseline, res) = run_op(&base, op, None);
        res.expect("baseline change succeeds");
        for k in 0..=baseline.calls.len() {
            for power_loss in [true, false] {
                let (snap, _) = run_op(&base, op, Some(k));
                verify_recovery(snap, op, power_loss);
            }
        }
    }
}

#[test]
fn crash_between_replace_keyring_and_sync_root_both_power_outcomes() {
    let base = build_base_fixture();
    let (baseline, res) = run_op(&base, OpKind::Rekey, None);
    res.expect("baseline rekey");
    let sync_idx = baseline
        .calls
        .iter()
        .position(|c| *c == "root.replace_keyring")
        .expect("replace_keyring call")
        + 1;
    assert_eq!(baseline.calls[sync_idx], "root.sync_root");

    for power_loss in [true, false] {
        let (snap, res) = run_op(&base, OpKind::Rekey, Some(sync_idx));
        assert!(matches!(res, Err(ChangeError::Uncertain(_))));
        assert_eq!(snap.world.0.borrow().states.len(), 2);
        let expected_gen = if power_loss {
            snap.old_gen
        } else {
            snap.old_gen + 1
        };
        assert_eq!(
            verify_recovery(snap, OpKind::Rekey, power_loss),
            Some(expected_gen)
        );
    }
}

fn first_call_index(calls: &[&str], name: &str) -> usize {
    calls.iter().position(|c| *c == name).expect("call present")
}

#[test]
fn retry_rekey_after_crash_post_state_write_erases_stale_state_dir() {
    let base = build_base_fixture();
    let (baseline, res) = run_op(&base, OpKind::Rekey, None);
    res.expect("baseline rekey");
    let write_idx = first_call_index(&baseline.calls, "states.write");
    let (snap, res) = run_op(&base, OpKind::Rekey, Some(write_idx + 1));
    // The crash fails every later call, the rollback guard's keyring read included.
    assert!(matches!(res, Err(ChangeError::KeyringUnreadable(_))));
    let stale_name = state_dir_name(snap.old_gen + 1);
    snap.world.restart_without_power_loss();
    let Start::Keyring(kr) = snap
        .world
        .with_env(false, |env| start(env, Platform::Phone))
        .expect("start")
    else {
        panic!("expected keyring");
    };
    let (mut store, fresh) = open_slot(&snap.world, &kr, kr.slots()[0].id);
    snap.world.insert_dummy_state(&stale_name);
    let mut rng = ScriptedEntropy::new();
    snap.world
        .with_env(false, |e| store.rekey(e, &mut rng, Rekey::Requested(fresh)))
        .expect("retry rekey");
    let inner = snap.world.0.borrow();
    let rec = inner.states.get(&stale_name).expect("new state dir");
    assert!(!rec.mixed_keys);
    assert_eq!(
        rec.key_id,
        key_hash(&store.current_state_key().expect("unlocked"))
    );
}
