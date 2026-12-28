//! A rollback deletes nothing once the desktop floor has moved past the session's generation.

use super::{ChangeError, NewFactor, NewSlot, Rekey};
use crate::fakes::{FakeWorld, ScriptedEntropy, WorldSwap};
use crate::platform::state_dir_name;
use crate::store::Store;

fn create_desktop() -> (FakeWorld, ScriptedEntropy, Store) {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let pwd = crate::Password::from_bytes(b"rollback-floor-1").unwrap();
    let factors = [NewFactor::Password {
        typed: &pwd,
        retyped: &pwd,
    }];
    let store = world
        .with_env(true, |e| {
            Store::create(
                e,
                &mut rng,
                crate::Platform::Desktop,
                &NewSlot { factors: &factors },
            )
        })
        .expect("create desktop");
    (world, rng, store)
}

/// Returns the index of `op` in a successful re-key of a copy of `store` on a copy of `world`.
fn probe_rekey_index(world: &FakeWorld, store: &Store, rng: &ScriptedEntropy, op: &str) -> usize {
    let probe = world.snapshot();
    let mut mk = crate::MasterKey::alloc_zeroed();
    mk.bytes_mut().copy_from_slice(store.master_key().bytes());
    let slot_set = crate::slot_set::open_slot_set(store.keyring(), store.master_key(), None);
    let binding = store.binding_key();
    let mut copy = Store::from_opened(store.keyring().clone(), slot_set.unwrap(), mk, binding);
    copy.set_session(store.session_id());
    probe.clear_calls();
    probe
        .with_env(true, |e| copy.rekey(e, &mut rng.clone(), Rekey::Monthly))
        .expect("probe desktop rekey");
    probe
        .calls()
        .iter()
        .position(|c| *c == op)
        .expect("op in re-key")
}

/// Raises the floor to 2 and fails the call at `op` in one step, then checks that the re-key
/// refuses, locks and keeps the staged `state-<g+1>`.
fn assert_floor_rise_at_failing_call_deletes_nothing(op: &str) {
    let (world, mut rng, mut store) = create_desktop();
    let idx = probe_rekey_index(&world, &store, &rng, op);
    world.clear_calls();
    world.set_swap_at(Some(WorldSwap {
        at: idx,
        floor: Some((store.store_id(), 2)),
        ..Default::default()
    }));
    world.set_fail_once_at(Some(idx));
    let err = world
        .with_env(true, |e| store.rekey(e, &mut rng, Rekey::Monthly))
        .unwrap_err();
    world.set_fail_once_at(None);

    assert_eq!(err, ChangeError::BelowFloor, "{op}");
    assert!(store.is_locked(), "{op}");
    assert!(!world.calls()[idx..].contains(&"root.erase_state"), "{op}");
    assert!(
        world.0.borrow().states.contains_key(&state_dir_name(2)),
        "{op}"
    );
    assert!(
        world.0.borrow().states.contains_key(&state_dir_name(1)),
        "{op}"
    );
}

#[test]
fn floor_rise_before_a_failing_state_check_deletes_nothing_and_locks() {
    assert_floor_rise_at_failing_call_deletes_nothing("states.check");
}

#[test]
fn floor_rise_before_a_failing_temp_write_deletes_nothing_and_locks() {
    assert_floor_rise_at_failing_call_deletes_nothing("root.write_temp");
}

#[test]
fn floor_rise_before_a_failing_rename_deletes_nothing_and_locks() {
    assert_floor_rise_at_failing_call_deletes_nothing("root.replace_keyring");
}
