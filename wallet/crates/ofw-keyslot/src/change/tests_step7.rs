//! Step 7 of a re-key sweeps everything the new keyring no longer names, in cleanup's order.

use super::tests::{open_phone, reauth_phone};
use super::tests_stale::{create_phone, pin_slot};
use super::{ChangeError, CleanupIssue, NewFactor, NewSlot, Rekey};
use crate::fakes::{FakeWorld, ScriptedEntropy};
use crate::format::FactorKind;
use crate::platform::{
    binding_alias, factor_alias, state_dir_name, KeyRole, BIND_ALIAS_PREFIX, FACTOR_ALIAS_PREFIX,
};

const STALE_BIND: &str = "openfrost.bind.00000000000000000000000000000099";

fn setup_failed_remove_leftovers() -> (FakeWorld, ScriptedEntropy, crate::SlotId, String) {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let s1 = create_phone(&world, &mut rng);
    let (mut store, fresh) = open_phone(&world, s1, None);
    let fp = NewSlot {
        factors: &[NewFactor::Fingerprint],
    };
    let s2 = world
        .with_env(false, |e| store.add(e, &mut rng, fresh, &fp))
        .expect("add s2");
    let rec2 = store.keyring().slots().iter().find(|s| s.id == s2).unwrap();
    let s2_alias = factor_alias(s2, FactorKind::Fingerprint, rec2.entries[0].salt);
    {
        let mut inner = world.0.borrow_mut();
        inner
            .sticky_states
            .insert(state_dir_name(store.state_gen()));
        inner
            .sticky_aliases
            .insert(binding_alias(store.binding_id()));
        inner.sticky_aliases.insert(s2_alias.clone());
    }
    let fresh2 = reauth_phone(&world, &mut store, s1, None);
    let err = world
        .with_env(false, |e| store.remove(e, &mut rng, fresh2, s2, &[s1]))
        .unwrap_err();
    assert!(matches!(err, ChangeError::Cleanup(_)) && store.is_locked());
    (world, rng, s1, s2_alias)
}

fn assert_only_live_artifacts(world: &FakeWorld, store: &crate::Store, removed_alias: &str) {
    let inner = world.0.borrow();
    assert_eq!(
        inner.states.keys().cloned().collect::<Vec<_>>(),
        vec![state_dir_name(store.state_gen())]
    );
    let binds: Vec<_> = inner
        .keystore
        .keys()
        .filter(|a| a.starts_with(BIND_ALIAS_PREFIX))
        .cloned()
        .collect();
    assert_eq!(binds, vec![binding_alias(store.binding_id())]);
    assert!(!inner.keystore.contains_key(removed_alias));
    let ks_count = inner
        .keystore
        .keys()
        .filter(|a| a.starts_with(FACTOR_ALIAS_PREFIX))
        .count();
    assert_eq!(ks_count, 1);
}

#[test]
fn rekey_step_seven_deletes_earlier_leftover_state_binding_and_factor_keys() {
    let (world, mut rng, s1, s2_alias) = setup_failed_remove_leftovers();
    // Reopen while sticky flags still hold, so leftovers stay for the follow-up re-key's step 7.
    let (mut store, _) = open_phone(&world, s1, None);
    assert!(store.cleanup_issue().is_some());
    {
        let mut inner = world.0.borrow_mut();
        inner.sticky_states.clear();
        inner.sticky_aliases.clear();
    }
    world
        .with_env(false, |e| store.rekey(e, &mut rng, Rekey::Monthly))
        .expect("follow-up rekey sweeps earlier leftovers");
    assert_only_live_artifacts(&world, &store, &s2_alias);
}

#[test]
fn rekey_step_seven_erases_state_directories_before_deleting_keys() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let s1 = create_phone(&world, &mut rng);
    let (mut store, _) = open_phone(&world, s1, None);
    world.clear_calls();
    world
        .with_env(false, |e| store.rekey(e, &mut rng, Rekey::Monthly))
        .expect("rekey");

    let calls = world.calls();
    let adopt_idx = calls.iter().position(|c| *c == "states.adopt").unwrap();
    let step7 = &calls[adopt_idx + 1..];
    let last_erase = step7
        .iter()
        .rposition(|c| *c == "root.erase_state")
        .unwrap();
    let sync_after_erase = step7[last_erase + 1..]
        .iter()
        .position(|c| *c == "root.sync_root")
        .map(|off| last_erase + 1 + off)
        .expect("sync_root after erase_state");
    let first_delete = step7.iter().position(|c| *c == "keystore.delete").unwrap();
    assert!(last_erase < sync_after_erase);
    assert!(sync_after_erase < first_delete);
}

#[test]
fn add_step_seven_deletes_nothing_even_when_leftovers_exist() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let s1 = create_phone(&world, &mut rng);
    let (mut store, fresh) = open_phone(&world, s1, None);
    let stale_state = state_dir_name(99);
    world.insert_dummy_state(&stale_state);
    world.insert_alias(STALE_BIND, KeyRole::Binding);

    world
        .with_env(false, |e| store.add(e, &mut rng, fresh, &pin_slot()))
        .expect("add");
    let inner = world.0.borrow();
    assert!(inner.states.contains_key(&stale_state));
    assert!(inner.keystore.contains_key(STALE_BIND));
}

fn probe_step_seven_after_listings(
    world: &FakeWorld,
    s1: crate::SlotId,
    rng: &ScriptedEntropy,
) -> (usize, usize) {
    let probe = world.snapshot();
    let mut ps = open_phone(&probe, s1, None).0;
    probe.clear_calls();
    probe
        .with_env(false, |e| ps.rekey(e, &mut rng.clone(), Rekey::Monthly))
        .expect("probe rekey");
    let calls = probe.calls();
    let adopt_idx = calls.iter().position(|c| *c == "states.adopt").unwrap();
    let first_aliases = calls[adopt_idx..]
        .iter()
        .position(|c| *c == "keystore.aliases")
        .map(|off| adopt_idx + off)
        .expect("step 7 keystore.aliases");
    (adopt_idx, first_aliases + 1)
}

#[test]
fn step_seven_rechecks_keyring_after_listings_deletes_nothing_and_locks() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let s1 = create_phone(&world, &mut rng);
    let (mut store, _) = open_phone(&world, s1, None);
    let old_state = state_dir_name(store.state_gen());
    let old_bind = binding_alias(store.binding_id());
    world.insert_alias(STALE_BIND, KeyRole::Binding);
    let (adopt_idx, swap_at) = probe_step_seven_after_listings(&world, s1, &rng);

    world.clear_calls();
    world.set_swap_keyring_at(Some((swap_at, Some(b"OFKR-step7-swapped".to_vec()))));
    let res = world.with_env(false, |e| store.rekey(e, &mut rng, Rekey::Monthly));

    let err = res.expect_err("step 7 must refuse after keyring swap");
    assert_eq!(err, ChangeError::Cleanup(CleanupIssue::KeyringChanged));
    assert!(store.is_locked());
    assert_eq!(store.current_state_key().err(), Some(crate::Locked));
    let step7_calls = &world.calls()[adopt_idx..];
    assert!(!step7_calls.contains(&"root.erase_state"));
    assert!(!step7_calls.contains(&"keystore.delete"));
    let inner = world.0.borrow();
    assert!(inner.states.contains_key(&old_state));
    assert!(inner.keystore.contains_key(&old_bind));
    assert!(inner.keystore.contains_key(STALE_BIND));
}

#[test]
fn step_seven_recheck_read_error_deletes_nothing_and_locks() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let s1 = create_phone(&world, &mut rng);
    let (mut store, _) = open_phone(&world, s1, None);
    let old_state = state_dir_name(store.state_gen());
    let old_bind = binding_alias(store.binding_id());
    let (adopt_idx, read_at) = probe_step_seven_after_listings(&world, s1, &rng);

    world.clear_calls();
    world.set_fail_once_at(Some(read_at));
    let err = world
        .with_env(false, |e| store.rekey(e, &mut rng, Rekey::Monthly))
        .expect_err("step 7 must refuse on keyring read error");
    world.set_fail_once_at(None);

    assert!(matches!(err, ChangeError::Cleanup(CleanupIssue::Io(_))));
    assert!(store.is_locked());
    assert!(!world.calls()[adopt_idx..].contains(&"root.erase_state"));
    assert!(!world.calls()[adopt_idx..].contains(&"keystore.delete"));
    assert!(world.0.borrow().states.contains_key(&old_state));
    assert!(world.0.borrow().keystore.contains_key(&old_bind));
}

fn probe_desktop_step_seven(
    world: &FakeWorld,
    store: &crate::Store,
    rng: &ScriptedEntropy,
) -> (usize, usize) {
    let probe = world.snapshot();
    let mut mk = crate::MasterKey::alloc_zeroed();
    mk.bytes_mut().copy_from_slice(store.master_key().bytes());
    let mut ps = crate::Store::from_opened(
        store.keyring().clone(),
        crate::slot_set::open_slot_set(store.keyring(), store.master_key(), None).unwrap(),
        mk,
        store.binding_key(),
    );
    ps.set_session(store.session_id());
    probe.clear_calls();
    probe
        .with_env(true, |e| ps.rekey(e, &mut rng.clone(), Rekey::Monthly))
        .expect("probe desktop rekey");
    let calls = probe.calls();
    let adopt_idx = calls.iter().position(|c| *c == "states.adopt").unwrap();
    let after_list = calls[adopt_idx..]
        .iter()
        .position(|c| *c == "root.states")
        .map(|off| adopt_idx + off + 1)
        .expect("step 7 root.states");
    (adopt_idx, after_list)
}

fn create_desktop_step7(world: &FakeWorld, rng: &mut ScriptedEntropy) -> crate::Store {
    let pwd = crate::Password::from_bytes(b"step7-floor-chk1").unwrap();
    let factors = [NewFactor::Password {
        typed: &pwd,
        retyped: &pwd,
    }];
    let spec = NewSlot { factors: &factors };
    world
        .with_env(true, |e| {
            crate::Store::create(e, rng, crate::Platform::Desktop, &spec)
        })
        .expect("create desktop")
}

#[test]
fn step_seven_rechecks_desktop_floor_after_listings_deletes_nothing_and_locks() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let mut store = create_desktop_step7(&world, &mut rng);
    let old_state = state_dir_name(store.state_gen());
    let (adopt_idx, after_list) = probe_desktop_step_seven(&world, &store, &rng);

    world.clear_calls();
    world.set_swap_at(Some(crate::fakes::WorldSwap {
        at: after_list,
        floor: Some((store.store_id(), 9)),
        ..Default::default()
    }));
    let err = world
        .with_env(true, |e| store.rekey(e, &mut rng, Rekey::Monthly))
        .expect_err("step 7 must refuse when floor exceeds new gen");
    assert_eq!(err, ChangeError::Cleanup(CleanupIssue::BelowFloor));
    assert!(store.is_locked());
    assert!(!world.calls()[adopt_idx..].contains(&"root.erase_state"));
    assert!(world.0.borrow().states.contains_key(&old_state));
    assert_eq!(world.0.borrow().floor.get(&store.store_id()), Some(&9));
}
