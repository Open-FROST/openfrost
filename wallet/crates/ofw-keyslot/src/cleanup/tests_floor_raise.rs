//! Desktop floor raises run even when deleting obsolete leftovers fails.

use super::CleanupError;
use crate::change::{ChangeError, CleanupIssue, NewFactor, NewSlot, Rekey};
use crate::fakes::{FakeWorld, ScriptedEntropy};
use crate::format::Platform;
use crate::password::Password;
use crate::platform::{state_dir_name, FloorError};
use crate::store::Store;

fn make_desktop_store(world: &FakeWorld, rng: &mut ScriptedEntropy) -> Store {
    let pwd = Password::from_bytes(b"floor-raise-pass").unwrap();
    let spec = NewSlot {
        factors: &[NewFactor::Password {
            typed: &pwd,
            retyped: &pwd,
        }],
    };
    world
        .with_env(true, |env| {
            Store::create(env, rng, Platform::Desktop, &spec)
        })
        .expect("create desktop store")
}

fn step_seven_erase_index(world: &FakeWorld, store: &Store, rng: &ScriptedEntropy) -> usize {
    let probe = world.snapshot();
    let mut probe_store = Store::from_opened(
        store.keyring().clone(),
        crate::slot_set::open_slot_set(store.keyring(), store.master_key(), None).unwrap(),
        {
            let mut mk = crate::MasterKey::alloc_zeroed();
            mk.bytes_mut().copy_from_slice(store.master_key().bytes());
            mk
        },
        store.binding_key(),
    );
    probe_store.set_session(store.session_id());
    probe.clear_calls();
    probe
        .with_env(true, |env| {
            probe_store.rekey(env, &mut rng.clone(), Rekey::Monthly)
        })
        .expect("probe rekey");
    probe
        .calls()
        .iter()
        .rposition(|c| *c == "root.erase_state")
        .expect("step 7 erase_state")
}

#[test]
fn step_seven_raises_floor_even_when_state_erase_fails() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let mut store = make_desktop_store(&world, &mut rng);
    let erase_idx = step_seven_erase_index(&world, &store, &rng);

    world.clear_calls();
    world.set_fail_once_at(Some(erase_idx));
    let err = world
        .with_env(true, |env| store.rekey(env, &mut rng, Rekey::Monthly))
        .unwrap_err();
    world.set_fail_once_at(None);

    assert!(matches!(err, ChangeError::Cleanup(CleanupIssue::Io(_))));
    assert!(store.is_locked());
    assert_eq!(store.current_state_key().err(), Some(crate::Locked));
    assert_eq!(world.0.borrow().floor.get(&store.store_id()), Some(&2));
}

#[test]
fn step_seven_floor_error_takes_precedence_and_locks_when_erase_also_fails() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let mut store = make_desktop_store(&world, &mut rng);
    let erase_idx = step_seven_erase_index(&world, &store, &rng);

    world.clear_calls();
    world.set_fail_once_at(Some(erase_idx));
    world.set_fail_floor_raise(Some(FloorError::Unavailable));
    let err = world
        .with_env(true, |env| store.rekey(env, &mut rng, Rekey::Monthly))
        .unwrap_err();
    world.set_fail_once_at(None);
    world.set_fail_floor_raise(None);

    assert_eq!(
        err,
        ChangeError::Cleanup(CleanupIssue::Floor(FloorError::Unavailable))
    );
    assert!(store.is_locked());
}

#[test]
fn cleanup_raises_floor_even_when_state_erase_fails() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let mut store = make_desktop_store(&world, &mut rng);
    world.0.borrow_mut().floor.clear();
    let stale = state_dir_name(9);
    world.insert_dummy_state(&stale);
    world.0.borrow_mut().sticky_states.insert(stale);

    let err = world.with_env(true, |env| store.cleanup(env)).unwrap_err();

    assert_eq!(err, CleanupError::StateStillPresent);
    assert!(!store.is_locked());
    assert_eq!(world.0.borrow().floor.get(&store.store_id()), Some(&1));
}

#[test]
fn cleanup_floor_error_takes_precedence_and_locks_when_erase_also_fails() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let mut store = make_desktop_store(&world, &mut rng);
    world.0.borrow_mut().floor.clear();
    let stale = state_dir_name(9);
    world.insert_dummy_state(&stale);
    world.0.borrow_mut().sticky_states.insert(stale);
    world.set_fail_floor_raise(Some(FloorError::Io));

    let err = world.with_env(true, |env| store.cleanup(env)).unwrap_err();
    world.set_fail_floor_raise(None);

    assert_eq!(err, CleanupError::Floor(FloorError::Io));
    assert!(store.is_locked());
}
