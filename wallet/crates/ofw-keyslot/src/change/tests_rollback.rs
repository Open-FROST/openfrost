//! A change that fails before its commit deletes every key it asked the platform to make, even a
//! key whose creation reported an error after the key came to exist.

use super::tests::{open_phone, reauth_phone};
use super::tests_stale::{create_phone, disk, pin_slot};
use super::{ChangeCause, ChangeError, Rekey};
use crate::fakes::{FakeWorld, ScriptedEntropy};
use crate::format::Platform;
use crate::platform::{KeyError, BIND_ALIAS_PREFIX};
use crate::store::Store;

#[test]
fn a_factor_key_that_failed_after_creation_is_rolled_back() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let slot = create_phone(&world, &mut rng);
    let (mut store, fresh) = open_phone(&world, slot, None);
    let before = disk(&world);

    world.0.borrow_mut().create_then_fail = true;
    let err = world.with_env(false, |env| store.add(env, &mut rng, fresh, &pin_slot()));
    world.0.borrow_mut().create_then_fail = false;

    let failed = ChangeCause::Keystore(KeyError::Unavailable);
    assert_eq!(err, Err(ChangeError::NotCommitted(failed)));
    assert_eq!(disk(&world), before);
}

#[test]
fn a_binding_key_that_failed_after_creation_is_rolled_back() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let slot = create_phone(&world, &mut rng);
    let (mut store, _) = open_phone(&world, slot, None);
    let before = disk(&world);

    world.0.borrow_mut().create_then_fail = true;
    let err = world.with_env(false, |env| store.rekey(env, &mut rng, Rekey::Monthly));
    world.0.borrow_mut().create_then_fail = false;

    let failed = ChangeCause::Keystore(KeyError::Unavailable);
    assert_eq!(err, Err(ChangeError::NotCommitted(failed)));
    assert_eq!(disk(&world), before);
}

fn replace_call_at(world: &FakeWorld, slot: crate::SlotId, rng: &ScriptedEntropy) -> usize {
    let probe = world.snapshot();
    let mut store = open_phone(&probe, slot, None).0;
    probe.clear_calls();
    probe
        .with_env(false, |env| {
            store.rekey(env, &mut rng.clone(), Rekey::Monthly)
        })
        .expect("probe rekey");
    probe
        .calls()
        .iter()
        .position(|c| *c == "root.replace_keyring")
        .expect("replace_keyring call")
}

#[test]
fn failed_rename_with_old_keyring_intact_rolls_back_and_stays_unlocked() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let slot = create_phone(&world, &mut rng);
    let (mut store, _) = open_phone(&world, slot, None);
    let before = disk(&world);
    let at = replace_call_at(&world, slot, &rng);

    world.clear_calls();
    world.set_fail_once_at(Some(at));
    let err = world
        .with_env(false, |env| store.rekey(env, &mut rng, Rekey::Monthly))
        .unwrap_err();
    world.set_fail_once_at(None);

    assert!(matches!(err, ChangeError::NotCommitted(ChangeCause::Io(_))));
    assert!(!store.is_locked());
    assert_eq!(disk(&world), before);
    assert!(world.0.borrow().volatile_temp.is_none());
}

#[test]
fn failed_rename_during_create_with_no_keyring_rolls_back() {
    let probe = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    probe
        .with_env(false, |env| {
            Store::create(env, &mut rng.clone(), Platform::Phone, &pin_slot())
        })
        .expect("probe create");
    let at = probe
        .calls()
        .iter()
        .position(|c| *c == "root.replace_keyring")
        .expect("replace_keyring");

    let world = FakeWorld::new();
    world.set_fail_once_at(Some(at));
    let err = world
        .with_env(false, |env| {
            Store::create(env, &mut rng, Platform::Phone, &pin_slot())
        })
        .unwrap_err();
    world.set_fail_once_at(None);

    assert!(matches!(err, ChangeError::NotCommitted(ChangeCause::Io(_))));
    assert!(world.0.borrow().states.is_empty());
    assert!(world.0.borrow().keystore.is_empty());
    assert!(world.0.borrow().volatile_temp.is_none());
}

#[test]
fn failed_rename_after_disk_changed_is_uncertain_deletes_nothing_and_locks() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let slot = create_phone(&world, &mut rng);
    let (mut store, _) = open_phone(&world, slot, None);

    world.0.borrow_mut().fail_replace_after_rename = true;
    let err = world
        .with_env(false, |env| store.rekey(env, &mut rng, Rekey::Monthly))
        .unwrap_err();
    world.0.borrow_mut().fail_replace_after_rename = false;

    assert!(matches!(err, ChangeError::Uncertain(_)));
    assert!(store.is_locked());
    let inner = world.0.borrow();
    assert_eq!(inner.states.len(), 2);
    let binds = inner
        .keystore
        .keys()
        .filter(|a| a.starts_with(BIND_ALIAS_PREFIX))
        .count();
    assert_eq!(binds, 2);
    drop(inner);
    let (reopened, _) = open_phone(&world, slot, None);
    assert_eq!(reopened.generation(), 2);
}

#[test]
fn failed_rename_with_unreadable_keyring_is_uncertain_and_deletes_nothing() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let slot = create_phone(&world, &mut rng);
    let (mut store, _) = open_phone(&world, slot, None);
    let at = replace_call_at(&world, slot, &rng);

    world.clear_calls();
    world.set_crash_at(Some(at));
    let err = world
        .with_env(false, |env| store.rekey(env, &mut rng, Rekey::Monthly))
        .unwrap_err();
    world.set_crash_at(None);

    assert!(matches!(err, ChangeError::Uncertain(_)));
    assert!(store.is_locked());
    assert_eq!(world.0.borrow().states.len(), 2);
}

#[test]
fn removing_slot_whose_factor_key_already_vanished_completes() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let s1 = create_phone(&world, &mut rng);
    let (mut store, fresh) = open_phone(&world, s1, None);
    let fp = super::NewSlot {
        factors: &[super::NewFactor::Fingerprint],
    };
    let s2 = world
        .with_env(false, |env| store.add(env, &mut rng, fresh, &fp))
        .expect("add fingerprint slot");
    let rec2 = store.keyring().slots().iter().find(|s| s.id == s2).unwrap();
    let fp_alias =
        crate::platform::factor_alias(s2, crate::FactorKind::Fingerprint, rec2.entries[0].salt);
    world.0.borrow_mut().keystore.remove(&fp_alias);
    world.0.borrow_mut().not_found_on_absent_delete = true;

    let fresh = reauth_phone(&world, &mut store, s1, None);
    world
        .with_env(false, |env| store.remove(env, &mut rng, fresh, s2, &[s1]))
        .expect("remove completes when factor key already vanished");
    assert_eq!(store.slot_ids(), vec![s1]);
    let _ = open_phone(&world, s1, None);
}

#[test]
fn cleanup_treats_not_found_on_delete_as_deleted_and_still_verifies() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let s1 = create_phone(&world, &mut rng);
    let (mut store, _) = open_phone(&world, s1, None);
    let stale_bind = "openfrost.bind.000000000000000000000000000000aa";
    world.insert_alias(stale_bind, crate::KeyRole::Binding);
    world.0.borrow_mut().delete_reports_not_found = true;

    world
        .with_env(false, |env| store.cleanup(env))
        .expect("cleanup treats NotFound as deleted");
    assert!(!world.0.borrow().keystore.contains_key(stale_bind));

    world.insert_alias(stale_bind, crate::KeyRole::Binding);
    world
        .0
        .borrow_mut()
        .sticky_aliases
        .insert(stale_bind.to_string());
    assert_eq!(
        world.with_env(false, |env| store.cleanup(env)),
        Err(crate::CleanupError::AliasStillPresent)
    );
}

#[test]
fn start_treats_not_found_on_leftover_delete_as_deleted() {
    let stale_bind = "openfrost.bind.000000000000000000000000000000aa";
    let empty = FakeWorld::new();
    empty.insert_alias(stale_bind, crate::KeyRole::Binding);
    empty.0.borrow_mut().delete_reports_not_found = true;
    assert_eq!(
        empty.with_env(false, |env| crate::start(env, Platform::Phone)),
        Ok(crate::Start::Empty)
    );
}

#[test]
fn start_creation_leftovers_and_temp_stay_gone_through_power_loss() {
    let world = FakeWorld::new();
    {
        let mut inner = world.0.borrow_mut();
        inner.volatile_temp = Some(b"stale-tmp".to_vec());
        inner.durable_temp = Some(b"stale-tmp".to_vec());
    }
    world.insert_dummy_state(&crate::platform::state_dir_name(1));
    assert_eq!(
        world.with_env(false, |env| crate::start(env, Platform::Phone)),
        Ok(crate::Start::Empty)
    );
    world.power_loss();
    assert!(world.0.borrow().states.is_empty());
    assert!(world.0.borrow().volatile_temp.is_none());
}

#[test]
fn rollback_erased_state_and_temp_stay_gone_through_power_loss() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let slot = create_phone(&world, &mut rng);
    let (mut store, _) = open_phone(&world, slot, None);
    let at = replace_call_at(&world, slot, &rng);

    world.clear_calls();
    world.set_fail_once_at(Some(at));
    let err = world
        .with_env(false, |env| store.rekey(env, &mut rng, Rekey::Monthly))
        .unwrap_err();
    world.set_fail_once_at(None);
    assert!(matches!(err, ChangeError::NotCommitted(ChangeCause::Io(_))));

    world.power_loss();
    let inner = world.0.borrow();
    assert_eq!(
        inner.states.keys().cloned().collect::<Vec<_>>(),
        vec![crate::platform::state_dir_name(1)]
    );
    assert!(inner.volatile_temp.is_none());
}
