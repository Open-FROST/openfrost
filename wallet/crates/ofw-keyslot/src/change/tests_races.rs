//! Keyring swap races right before destructive cleanup and commit steps.

use std::collections::BTreeSet;

use super::tests::open_phone;
use super::tests_stale::{create_phone, pin_slot};
use super::{ChangeError, NewFactor, NewSlot, Rekey};
use crate::cleanup::CleanupError;
use crate::fakes::{FakeWorld, ScriptedEntropy, WorldSwap};
use crate::format::Platform;
use crate::keys::SlotId;
use crate::password::Password;
use crate::platform::{state_dir_name, KeyRole};
use crate::store::{Locked, Store};

const FOREIGN_BIND: &str = "openfrost.bind.99999999999999999999999999999999";
const FOREIGN_KEYRING: &[u8] = b"OFKR-swapped-by-file-writer";

fn state_names(world: &FakeWorld) -> BTreeSet<String> {
    world.0.borrow().states.keys().cloned().collect()
}

fn alias_names(world: &FakeWorld) -> BTreeSet<String> {
    world.0.borrow().keystore.keys().cloned().collect()
}

fn assert_locked_and_wiped(store: &Store, hooks: Vec<ofw_secret::DropHook>) {
    assert!(store.is_locked());
    assert_eq!(store.current_state_key().err(), Some(Locked));
    assert!(!hooks.is_empty());
    for hook in hooks {
        let snap = hook.lock().unwrap().take().expect("secret wiped on lock");
        assert_eq!(snap.len, 0);
        assert!(snap.bytes.iter().all(|&b| b == 0));
    }
}

fn probe_last_call(world: &FakeWorld, op_name: &str, run: impl FnOnce(&FakeWorld)) -> usize {
    let probe = world.snapshot();
    probe.clear_calls();
    run(&probe);
    probe
        .calls()
        .iter()
        .rposition(|c| *c == op_name)
        .expect("probe call present")
}

#[test]
fn cleanup_rechecks_keyring_after_listings_and_deletes_nothing_on_swap() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let slot = create_phone(&world, &mut rng);
    let (mut store, _) = open_phone(&world, slot, None);
    let hooks = store.record_secret_drops();
    world.insert_dummy_state(&state_dir_name(9));
    world.insert_dummy_state(&state_dir_name(99));
    world.insert_alias(FOREIGN_BIND, KeyRole::Binding);
    let states_before = state_names(&world);
    let aliases_before = alias_names(&world);

    // Call 4 on phone is keystore.aliases, the final listing call before apply_plan.
    world.clear_calls();
    world.set_swap_keyring_at(Some((4, Some(FOREIGN_KEYRING.to_vec()))));
    let err = world.with_env(false, |env| store.cleanup(env)).unwrap_err();

    assert_eq!(err, CleanupError::KeyringChanged);
    assert_locked_and_wiped(&store, hooks);
    assert!(!world.calls().contains(&"root.erase_state"));
    assert!(!world.calls().contains(&"keystore.delete"));
    assert_eq!(state_names(&world), states_before);
    assert_eq!(alias_names(&world), aliases_before);
    assert_eq!(
        world.0.borrow().volatile_keyring.as_deref(),
        Some(FOREIGN_KEYRING)
    );
}

fn assert_swapped_untouched(
    world: &FakeWorld,
    swap_at: usize,
    states_before: &BTreeSet<String>,
    aliases_before: &BTreeSet<String>,
) {
    let after_swap = &world.calls()[swap_at..];
    assert!(!world.calls().contains(&"root.write_temp"));
    assert!(!after_swap.contains(&"root.erase_state"));
    assert!(!after_swap.contains(&"keystore.delete"));
    assert!(!after_swap.contains(&"root.delete_temp"));
    assert!(states_before.is_subset(&state_names(world)));
    assert!(aliases_before.is_subset(&alias_names(world)));
    assert_eq!(
        world.0.borrow().volatile_keyring.as_deref(),
        Some(FOREIGN_KEYRING)
    );
}

fn create_desktop_race_store(world: &FakeWorld, rng: &mut ScriptedEntropy) -> Store {
    let pwd = Password::from_bytes(b"desk-race-clean1").unwrap();
    let spec = NewSlot {
        factors: &[NewFactor::Password {
            typed: &pwd,
            retyped: &pwd,
        }],
    };
    world
        .with_env(true, |e| Store::create(e, rng, Platform::Desktop, &spec))
        .expect("create desktop")
}

#[test]
fn desktop_cleanup_recheck_on_swap_skips_deletions_and_floor_raise() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let mut store = create_desktop_race_store(&world, &mut rng);
    world.0.borrow_mut().floor.clear();
    world.insert_dummy_state(&state_dir_name(9));
    let states_before = state_names(&world);

    // Call 4 on desktop is root.states, the listing call before the pre-delete re-check.
    world.clear_calls();
    world.set_swap_keyring_at(Some((4, Some(FOREIGN_KEYRING.to_vec()))));
    let err = world.with_env(true, |env| store.cleanup(env)).unwrap_err();

    assert_eq!(err, CleanupError::KeyringChanged);
    assert!(store.is_locked());
    assert_eq!(store.current_state_key().err(), Some(Locked));
    assert!(!world.calls().contains(&"root.erase_state"));
    assert!(!world.calls().contains(&"floor.raise"));
    assert!(world.0.borrow().floor.is_empty());
    assert_eq!(state_names(&world), states_before);
}

fn setup_rekey_swap_world() -> (FakeWorld, ScriptedEntropy, SlotId, Store, crate::Fresh) {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let slot = create_phone(&world, &mut rng);
    let (store, fresh) = open_phone(&world, slot, None);
    world.insert_alias(FOREIGN_BIND, KeyRole::Binding);
    (world, rng, slot, store, fresh)
}

#[test]
fn rekey_rechecks_keyring_before_erase_and_keeps_appearing_state_dir() {
    let (world, mut rng, slot, mut store, _) = setup_rekey_swap_world();
    let live_gen2 = state_dir_name(2);
    let swap_at = probe_last_call(&world, "keystore.answer", |probe| {
        let mut ps = open_phone(probe, slot, None).0;
        probe.clear_calls();
        probe
            .with_env(false, |e| ps.rekey(e, &mut rng.clone(), Rekey::Monthly))
            .expect("probe rekey");
    });
    let hooks = store.record_secret_drops();
    world.insert_dummy_state(&live_gen2);
    let want_key_id = world.0.borrow().states[&live_gen2].key_id;
    let (states_before, aliases_before) = (state_names(&world), alias_names(&world));

    world.clear_calls();
    world.set_swap_keyring_at(Some((swap_at, Some(FOREIGN_KEYRING.to_vec()))));
    let err = world
        .with_env(false, |e| store.rekey(e, &mut rng, Rekey::Monthly))
        .unwrap_err();

    assert_eq!(err, ChangeError::StaleStore);
    assert_locked_and_wiped(&store, hooks);
    assert!(!world.calls().contains(&"root.erase_state"));
    assert_eq!(world.0.borrow().states[&live_gen2].key_id, want_key_id);
    assert_swapped_untouched(&world, 0, &states_before, &aliases_before);
}

#[test]
fn add_rechecks_keyring_before_write_temp_deletes_nothing_and_locks() {
    let (world, mut rng, slot, mut store, fresh) = setup_rekey_swap_world();
    let swap_at = probe_last_call(&world, "keystore.answer", |probe| {
        let (mut ps, pf) = open_phone(probe, slot, None);
        probe.clear_calls();
        probe
            .with_env(false, |e| ps.add(e, &mut rng.clone(), pf, &pin_slot()))
            .expect("probe add");
    });
    let hooks = store.record_secret_drops();
    let (states_before, aliases_before) = (state_names(&world), alias_names(&world));

    world.clear_calls();
    world.set_swap_keyring_at(Some((swap_at, Some(FOREIGN_KEYRING.to_vec()))));
    let err = world
        .with_env(false, |e| store.add(e, &mut rng, fresh, &pin_slot()))
        .unwrap_err();

    assert_eq!(err, ChangeError::StaleStore);
    assert_locked_and_wiped(&store, hooks);
    assert_swapped_untouched(&world, swap_at, &states_before, &aliases_before);
}

#[test]
fn create_rechecks_keyring_before_erase_and_keeps_appearing_state_dir() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let live_gen1 = state_dir_name(1);
    world.insert_dummy_state(&live_gen1);
    world.insert_alias(FOREIGN_BIND, KeyRole::Binding);
    let want_key_id = world.0.borrow().states[&live_gen1].key_id;
    let (states_before, aliases_before) = (state_names(&world), alias_names(&world));
    // Call 0 in phone create is require_empty_root's keyring read. Call 1 is keystore.create for
    // the new binding key, right before write_rekey_state reads the keyring again.
    world.clear_calls();
    world.set_swap_at(Some(WorldSwap {
        at: 1,
        keyring: Some(Some(FOREIGN_KEYRING.to_vec())),
        ..Default::default()
    }));
    let err = world
        .with_env(false, |e| {
            Store::create(e, &mut rng, Platform::Phone, &pin_slot())
        })
        .unwrap_err();

    assert_eq!(err, ChangeError::StoreExists);
    assert!(!world.calls().contains(&"root.erase_state"));
    assert_eq!(world.0.borrow().states[&live_gen1].key_id, want_key_id);
    assert_swapped_untouched(&world, 0, &states_before, &aliases_before);
}
