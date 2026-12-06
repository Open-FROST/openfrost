//! Tests that public [`Store::open`] runs cleanup as its last step and drops secrets on failure.

use super::{take_open_drop_hooks, Inputs, MissingFloor, OpenError};
use crate::change::{NewFactor, NewSlot};
use crate::cleanup::CleanupError;
use crate::fakes::{phone_store_at_state_gen_ten, FakeWorld, ScriptedEntropy};
use crate::format::Platform;
use crate::password::Password;
use crate::platform::{
    binding_alias, state_dir_name, FloorError, KeyRole, BIND_ALIAS_PREFIX, FACTOR_ALIAS_PREFIX,
};
use crate::store::Store;

const STALE_BIND: &str = "openfrost.bind.00000000000000000000000000000088";
const STALE_FACTOR: &str = "openfrost.ks.88888888888888888888888888888888.01.8888888888888888";

fn phone_store_with_leftovers() -> (FakeWorld, crate::Keyring, crate::SlotId, String) {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let pin = NewSlot {
        factors: &[NewFactor::PhonePin],
    };
    let store = world
        .with_env(false, |e| Store::create(e, &mut rng, Platform::Phone, &pin))
        .expect("create phone");
    let stale_state = state_dir_name(9);
    world.insert_dummy_state(&stale_state);
    world.insert_alias(STALE_BIND, KeyRole::Binding);
    world.insert_alias(STALE_FACTOR, KeyRole::PhonePin);
    (
        world,
        store.keyring().clone(),
        store.slot_ids()[0],
        stale_state,
    )
}

fn assert_opened_secrets_wiped() {
    let hooks = take_open_drop_hooks();
    assert!(hooks.len() >= 3);
    for hook in hooks {
        let snap = hook
            .lock()
            .unwrap()
            .take()
            .expect("Store::open must drop and wipe secrets when cleanup fails");
        assert_eq!(snap.len, 0);
        assert!(snap.bytes.iter().all(|&b| b == 0));
    }
}

#[test]
fn plain_open_leaves_exactly_one_state_dir_and_one_binding_key() {
    let (world, kr, slot, stale_state) = phone_store_with_leftovers();
    let (store, _) = world
        .with_env(false, |e| {
            Store::open(e, &kr, slot, &Inputs::default(), MissingFloor::Refuse)
        })
        .expect("plain open cleans up");
    assert_eq!(store.cleanup_issue(), None);
    let inner = world.0.borrow();
    assert_eq!(
        inner.states.keys().cloned().collect::<Vec<_>>(),
        vec![state_dir_name(store.state_gen())]
    );
    assert!(!inner.states.contains_key(&stale_state));
    let binds: Vec<_> = inner
        .keystore
        .keys()
        .filter(|a| a.starts_with(BIND_ALIAS_PREFIX))
        .cloned()
        .collect();
    assert_eq!(binds, vec![binding_alias(store.binding_id())]);
    assert!(!inner.keystore.contains_key(STALE_FACTOR));
    let factors = inner
        .keystore
        .keys()
        .filter(|a| a.starts_with(FACTOR_ALIAS_PREFIX))
        .count();
    assert_eq!(factors, 1);
}

#[test]
fn open_whose_cleanup_sync_fails_returns_cleanup_sync_and_deletes_nothing() {
    let (world, kr, slot, stale_state) = phone_store_with_leftovers();
    for fail_keyring_sync in [true, false] {
        let _ = take_open_drop_hooks();
        world.0.borrow_mut().fail_sync_keyring = fail_keyring_sync;
        world.0.borrow_mut().fail_sync_root = !fail_keyring_sync;
        let err = world
            .with_env(false, |e| {
                Store::open(e, &kr, slot, &Inputs::default(), MissingFloor::Refuse)
            })
            .unwrap_err();
        world.0.borrow_mut().fail_sync_keyring = false;
        world.0.borrow_mut().fail_sync_root = false;
        assert!(matches!(err, OpenError::Cleanup(CleanupError::Sync(_))));
        assert_opened_secrets_wiped();
        let inner = world.0.borrow();
        assert!(inner.states.contains_key(&stale_state));
        assert!(inner.keystore.contains_key(STALE_BIND));
        assert!(inner.keystore.contains_key(STALE_FACTOR));
    }
}

#[test]
fn desktop_open_whose_floor_raise_fails_returns_cleanup_floor() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let pwd = Password::from_bytes(b"open-floor-fail1").unwrap();
    let f = [NewFactor::Password {
        typed: &pwd,
        retyped: &pwd,
    }];
    let created = world
        .with_env(true, |e| {
            Store::create(e, &mut rng, Platform::Desktop, &NewSlot { factors: &f })
        })
        .expect("create desktop");
    world.set_fail_floor_raise(Some(FloorError::Unavailable));
    let _ = take_open_drop_hooks();
    let inputs = Inputs {
        password: Some(&pwd),
    };
    let (kr, slot) = (created.keyring().clone(), created.slot_ids()[0]);
    let err = world
        .with_env(true, |e| {
            Store::open(e, &kr, slot, &inputs, MissingFloor::Refuse)
        })
        .unwrap_err();
    world.set_fail_floor_raise(None);
    let want = OpenError::Cleanup(CleanupError::Floor(FloorError::Unavailable));
    assert_eq!(err, want);
    assert_opened_secrets_wiped();
}

#[test]
fn open_keeps_live_state_directory_listed_in_uppercase() {
    let (world, store) = phone_store_at_state_gen_ten();
    let (kr, slot) = (store.keyring().clone(), store.slot_ids()[0]);
    let rec = world
        .0
        .borrow_mut()
        .states
        .remove("state-000000000000000a")
        .expect("live state");
    world
        .0
        .borrow_mut()
        .states
        .insert("state-000000000000000A".to_string(), rec);
    world.clear_calls();
    world
        .with_env(false, |e| {
            Store::open(e, &kr, slot, &Inputs::default(), MissingFloor::Refuse)
        })
        .expect("open keeps uppercase live state");
    assert!(world
        .0
        .borrow()
        .states
        .contains_key("state-000000000000000A"));
    assert!(!world.calls().contains(&"root.erase_state"));
}

#[test]
fn start_creation_sweep_erases_only_sixteen_digit_state_names() {
    let world = FakeWorld::new();
    let keep = [
        "state-000000000000001",
        "state-00000000000000001",
        "state-xyz",
    ];
    for name in keep {
        world.insert_dummy_state(name);
    }
    world.insert_dummy_state(&state_dir_name(10));
    world.insert_dummy_state("state-000000000000000B");
    let res = world.with_env(false, |e| crate::start(e, Platform::Phone));
    assert_eq!(res, Ok(crate::Start::Empty));
    let inner = world.0.borrow();
    assert!(!inner.states.contains_key(&state_dir_name(10)));
    assert!(!inner.states.contains_key("state-000000000000000B"));
    for name in keep {
        assert!(inner.states.contains_key(name));
    }
}

fn desktop_store_with_leftover(
    pwd: &Password,
) -> (FakeWorld, crate::Keyring, crate::SlotId, String) {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let f = [NewFactor::Password {
        typed: pwd,
        retyped: pwd,
    }];
    let created = world
        .with_env(true, |e| {
            Store::create(e, &mut rng, Platform::Desktop, &NewSlot { factors: &f })
        })
        .expect("create desktop");
    let stale = state_dir_name(9);
    world.insert_dummy_state(&stale);
    world.0.borrow_mut().floor.clear();
    (
        world,
        created.keyring().clone(),
        created.slot_ids()[0],
        stale,
    )
}

#[test]
fn sticky_erase_state_failure_still_opens_reports_issue_and_raises_floor() {
    let pwd = Password::from_bytes(b"open-housekeep-1").unwrap();
    let (world, kr, slot, stale) = desktop_store_with_leftover(&pwd);
    world.0.borrow_mut().fail_erase_state = true;
    let inputs = Inputs {
        password: Some(&pwd),
    };
    let (store, _) = world
        .with_env(true, |e| {
            Store::open(e, &kr, slot, &inputs, MissingFloor::Accept)
        })
        .expect("housekeeping erase failure must not deny the store");
    assert!(matches!(store.cleanup_issue(), Some(CleanupError::Io(_))));
    assert_eq!(world.0.borrow().floor.get(&store.store_id()), Some(&1));

    world.0.borrow_mut().fail_erase_state = false;
    let (clean, _) = world
        .with_env(true, |e| {
            Store::open(e, &kr, slot, &inputs, MissingFloor::Refuse)
        })
        .expect("retry open cleans up");
    assert_eq!(clean.cleanup_issue(), None);
    assert!(!world.0.borrow().states.contains_key(&stale));
}

#[test]
fn sticky_keystore_delete_failure_still_opens_and_reports_issue() {
    let (world, kr, slot, stale_state) = phone_store_with_leftovers();
    world.0.borrow_mut().fail_delete_alias = true;
    let (store, _) = world
        .with_env(false, |e| {
            Store::open(e, &kr, slot, &Inputs::default(), MissingFloor::Refuse)
        })
        .expect("housekeeping delete failure must not deny the store");
    assert!(matches!(
        store.cleanup_issue(),
        Some(CleanupError::Keystore(_))
    ));
    assert!(!world.0.borrow().states.contains_key(&stale_state));
    assert!(world.0.borrow().keystore.contains_key(STALE_BIND));

    world.0.borrow_mut().fail_delete_alias = false;
    let (clean, _) = world
        .with_env(false, |e| {
            Store::open(e, &kr, slot, &Inputs::default(), MissingFloor::Refuse)
        })
        .expect("retry open deletes leftovers");
    assert_eq!(clean.cleanup_issue(), None);
    assert!(!world.0.borrow().keystore.contains_key(STALE_BIND));
    assert!(!world.0.borrow().keystore.contains_key(STALE_FACTOR));
}
