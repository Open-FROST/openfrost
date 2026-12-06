//! A session acts only on the keyring it opened: create needs an empty root, and a change or a
//! cleanup refuses when the keyring on disk has moved on.

use std::collections::BTreeSet;

use super::tests::open_phone;
use super::{ChangeError, NewFactor, NewSlot, Rekey};
use crate::cleanup::CleanupError;
use crate::fakes::{FakeWorld, ScriptedEntropy};
use crate::format::Platform;
use crate::keys::SlotId;
use crate::store::{Locked, Store};

/// The parts of a fake world that a refused call must leave as they were.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Disk {
    keyring: Option<Vec<u8>>,
    temp: Option<Vec<u8>>,
    states: Vec<(String, [u8; 32])>,
    aliases: BTreeSet<String>,
}

pub(super) fn disk(world: &FakeWorld) -> Disk {
    let inner = world.0.borrow();
    Disk {
        keyring: inner.volatile_keyring.clone(),
        temp: inner.volatile_temp.clone(),
        states: inner
            .states
            .iter()
            .map(|(name, rec)| (name.clone(), rec.key_id))
            .collect(),
        aliases: inner.keystore.keys().cloned().collect(),
    }
}

pub(super) fn pin_slot() -> NewSlot<'static> {
    NewSlot {
        factors: &[NewFactor::PhonePin],
    }
}

pub(super) fn create_phone(world: &FakeWorld, rng: &mut ScriptedEntropy) -> SlotId {
    let store = world
        .with_env(false, |env| {
            Store::create(env, rng, Platform::Phone, &pin_slot())
        })
        .expect("create phone store");
    store.slot_ids()[0]
}

#[test]
fn create_refuses_a_root_that_already_holds_a_keyring() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let slot = create_phone(&world, &mut rng);
    let before = disk(&world);

    let err = world
        .with_env(false, |env| {
            Store::create(env, &mut rng, Platform::Phone, &pin_slot())
        })
        .expect_err("a second create must refuse");

    assert_eq!(err, ChangeError::StoreExists);
    assert_eq!(disk(&world), before);
    let _ = open_phone(&world, slot, None);
}

fn assert_wiped_and_locked(store: &mut Store, hooks: Vec<ofw_secret::DropHook>) {
    assert!(store.is_locked());
    assert_eq!(store.current_state_key().err(), Some(Locked));
    assert!(!hooks.is_empty());
    for hook in hooks {
        let snap = hook
            .lock()
            .unwrap()
            .take()
            .expect("secret must wipe when store locks");
        assert_eq!(snap.len, 0);
        assert!(snap.bytes.iter().all(|&b| b == 0));
    }
}

fn setup_stale_session() -> (FakeWorld, ScriptedEntropy, SlotId, Store, crate::Fresh) {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let slot = create_phone(&world, &mut rng);
    let (stale, fresh) = open_phone(&world, slot, None);
    let snap = world.snapshot();
    let (mut current, _) = open_phone(&snap, slot, None);
    snap.with_env(false, |env| current.rekey(env, &mut rng, Rekey::Monthly))
        .expect("the current session re-keys");
    let (mut dst, src) = (world.0.borrow_mut(), snap.0.borrow());
    dst.volatile_keyring = src.volatile_keyring.clone();
    dst.durable_keyring = src.durable_keyring.clone();
    dst.states = src.states.clone();
    dst.keystore = src.keystore.clone();
    drop((src, dst));
    (world, rng, slot, stale, fresh)
}

#[test]
fn stale_rekey_refuses_locks_and_changes_nothing() {
    let (world, mut rng, slot, mut stale, _) = setup_stale_session();
    let hooks = stale.record_secret_drops();
    let before = disk(&world);

    let err = world.with_env(false, |env| stale.rekey(env, &mut rng, Rekey::Monthly));
    assert_eq!(err, Err(ChangeError::StaleStore));
    assert_wiped_and_locked(&mut stale, hooks);
    assert_eq!(
        world.with_env(false, |env| stale.cleanup(env)),
        Err(CleanupError::Locked)
    );
    assert_eq!(disk(&world), before);
    assert_eq!(open_phone(&world, slot, None).0.generation(), 2);
}

#[test]
fn stale_add_refuses_locks_and_changes_nothing() {
    let (world, mut rng, slot, mut stale, fresh) = setup_stale_session();
    let hooks = stale.record_secret_drops();
    let before = disk(&world);

    let err = world.with_env(false, |env| stale.add(env, &mut rng, fresh, &pin_slot()));
    assert_eq!(err, Err(ChangeError::StaleStore));
    assert_wiped_and_locked(&mut stale, hooks);
    assert_eq!(
        world.with_env(false, |env| stale.rekey(env, &mut rng, Rekey::Monthly)),
        Err(ChangeError::Locked)
    );
    assert_eq!(disk(&world), before);
    assert_eq!(open_phone(&world, slot, None).0.generation(), 2);
}

#[test]
fn cleanup_from_a_stale_session_locks_and_deletes_nothing() {
    let (world, mut rng, slot, mut stale, _) = setup_stale_session();
    let hooks = stale.record_secret_drops();
    let before = disk(&world);

    let err = world
        .with_env(false, |env| stale.cleanup(env))
        .expect_err("a stale cleanup must refuse");

    assert_eq!(err, CleanupError::KeyringChanged);
    assert_wiped_and_locked(&mut stale, hooks);
    assert_eq!(
        world.with_env(false, |env| stale.cleanup(env)),
        Err(CleanupError::Locked)
    );
    assert_eq!(
        world.with_env(false, |env| stale.rekey(env, &mut rng, Rekey::Monthly)),
        Err(ChangeError::Locked)
    );
    assert_eq!(disk(&world), before);
    let _ = open_phone(&world, slot, None);
}

/// Runs a monthly re-key on a copy of `world` and returns the index of its first `call`.
fn rekey_call_index(world: &FakeWorld, slot: SlotId, rng: &ScriptedEntropy, call: &str) -> usize {
    let probe = world.snapshot();
    let mut probe_store = open_phone(&probe, slot, None).0;
    probe.clear_calls();
    probe
        .with_env(false, |env| {
            probe_store.rekey(env, &mut rng.clone(), Rekey::Monthly)
        })
        .expect("probe re-key");
    probe
        .calls()
        .iter()
        .position(|name| *name == call)
        .expect("the re-key makes the call")
}

/// Fails the re-key's `call` once, then checks that the old session can neither clean up nor
/// change the store, and that the new keyring still opens.
fn old_session_is_refused_after_failed(call: &str, expect: fn(&ChangeError) -> bool) {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let slot = create_phone(&world, &mut rng);
    let (mut store, _) = open_phone(&world, slot, None);
    let at = rekey_call_index(&world, slot, &rng, call);

    world.clear_calls();
    world.set_fail_once_at(Some(at));
    let err = world.with_env(false, |env| store.rekey(env, &mut rng, Rekey::Monthly));
    assert!(expect(
        &err.expect_err("the injected failure stops the re-key")
    ));
    world.set_fail_once_at(None);
    let before = disk(&world);

    let cleanup = world.with_env(false, |env| store.cleanup(env));
    assert_eq!(cleanup, Err(CleanupError::Locked));
    let again = world.with_env(false, |env| store.rekey(env, &mut rng, Rekey::Monthly));
    assert_eq!(again, Err(ChangeError::Locked));
    assert_eq!(disk(&world), before);
    world.restart_without_power_loss();
    let (reopened, _) = open_phone(&world, slot, None);
    assert_eq!(reopened.generation(), store.generation() + 1);
}

#[test]
fn the_old_session_after_an_uncertain_commit_deletes_nothing() {
    old_session_is_refused_after_failed("root.sync_root", |err| {
        matches!(err, ChangeError::Uncertain(_))
    });
}

#[test]
fn the_old_session_after_a_failed_adoption_deletes_nothing() {
    old_session_is_refused_after_failed("states.adopt", |err| {
        matches!(err, ChangeError::Damaged(_))
    });
}
