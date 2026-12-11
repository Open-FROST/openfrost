//! Tests for [`Store::reauthenticate`] returning `Fresh` without keeping a second store.

use super::{take_reauth_drop_hooks, Inputs, OpenError};
use crate::change::{NewFactor, NewSlot};
use crate::fakes::{FakeWorld, ScriptedEntropy};
use crate::format::{FactorKind, Platform};
use crate::keys::SlotId;
use crate::password::Password;
use crate::platform::{factor_alias, state_dir_name, FloorError};
use crate::store::Store;

fn create_desktop_pwd(world: &FakeWorld, rng: &mut ScriptedEntropy, pwd: &Password) -> Store {
    let spec = NewSlot {
        factors: &[NewFactor::Password {
            typed: pwd,
            retyped: pwd,
        }],
    };
    world
        .with_env(true, |e| Store::create(e, rng, Platform::Desktop, &spec))
        .expect("create desktop")
}

fn assert_wrong_desktop_reauth_refused(world: &FakeWorld, store: &mut Store, slot: SlotId) {
    let wrong = Password::from_bytes(b"reauth-bad-pass1").unwrap();
    let bad = Inputs {
        password: Some(&wrong),
    };
    assert_eq!(
        world
            .with_env(true, |e| store.reauthenticate(e, slot, &bad))
            .unwrap_err(),
        OpenError::WrapFailed
    );
    assert_eq!(
        world
            .with_env(true, |e| store.reauthenticate(e, slot, &Inputs::default()))
            .unwrap_err(),
        OpenError::MissingPassword
    );
    let unknown = SlotId::new([0xff; 16]);
    assert_eq!(
        world
            .with_env(true, |e| store.reauthenticate(e, unknown, &bad))
            .unwrap_err(),
        OpenError::SlotNotFound
    );
}

fn add_desktop_pwd(
    world: &FakeWorld,
    store: &mut Store,
    rng: &mut ScriptedEntropy,
    fresh: crate::Fresh,
    pwd: &Password,
) {
    let f = [NewFactor::Password {
        typed: pwd,
        retyped: pwd,
    }];
    world
        .with_env(true, |e| store.add(e, rng, fresh, &NewSlot { factors: &f }))
        .expect("add accepts Fresh from reauthenticate");
}

#[test]
fn desktop_reauthenticate_refuses_wrong_factors_and_gives_fresh_for_add() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let good = Password::from_bytes(b"reauth-good-pass").unwrap();
    let pwd2 = Password::from_bytes(b"reauth-slot-two2").unwrap();
    let mut store = create_desktop_pwd(&world, &mut rng, &good);
    let slot = store.slot_ids()[0];
    let stale = state_dir_name(99);
    world.insert_dummy_state(&stale);

    assert_wrong_desktop_reauth_refused(&world, &mut store, slot);
    let ok = Inputs {
        password: Some(&good),
    };
    world.clear_calls();
    let fresh = world
        .with_env(true, |e| store.reauthenticate(e, slot, &ok))
        .expect("reauthenticate succeeds");
    assert_eq!(world.calls(), vec!["floor.read", "root.read_keyring"]);
    assert!(world.0.borrow().states.contains_key(&stale));
    add_desktop_pwd(&world, &mut store, &mut rng, fresh, &pwd2);
    assert_eq!(store.slot_ids().len(), 2);
}

fn assert_hooks_wiped(hooks: Vec<ofw_secret::DropHook>) {
    assert!(hooks.len() >= 3);
    for hook in hooks {
        let snap = hook
            .lock()
            .unwrap()
            .take()
            .expect("opened secret must drop before reauthenticate returns");
        assert_eq!(snap.len, 0);
        assert!(snap.bytes.iter().all(|&b| b == 0));
    }
}

fn create_phone_pin(world: &FakeWorld, rng: &mut ScriptedEntropy) -> (Store, SlotId) {
    let pin = NewSlot {
        factors: &[NewFactor::PhonePin],
    };
    let store = world
        .with_env(false, |e| Store::create(e, rng, Platform::Phone, &pin))
        .expect("create phone");
    let slot = store.slot_ids()[0];
    (store, slot)
}

#[test]
fn phone_reauthenticate_refuses_wrong_key_and_drops_opened_secrets() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let (mut store, slot) = create_phone_pin(&world, &mut rng);
    let salt = store.keyring().slots()[0].entries[0].salt;
    let alias = factor_alias(slot, FactorKind::PhonePin, salt);

    world.set_wrong_key(&alias, true);
    let bad = world
        .with_env(false, |e| store.reauthenticate(e, slot, &Inputs::default()))
        .unwrap_err();
    assert_eq!(bad, OpenError::WrapFailed);
    world.set_wrong_key(&alias, false);

    let live_hooks = store.record_secret_drops();
    let _ = take_reauth_drop_hooks();
    let fresh = world
        .with_env(false, |e| store.reauthenticate(e, slot, &Inputs::default()))
        .expect("phone reauthenticate");
    assert_hooks_wiped(take_reauth_drop_hooks());
    assert!(live_hooks.iter().all(|h| h.lock().unwrap().is_none()));
    let pin = NewSlot {
        factors: &[NewFactor::PhonePin],
    };
    world
        .with_env(false, |e| store.add(e, &mut rng, fresh, &pin))
        .expect("add accepts phone Fresh");
}

#[test]
fn locked_store_refuses_reauthenticate_without_platform_calls() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let (mut store, slot) = create_phone_pin(&world, &mut rng);
    store.lock();
    world.clear_calls();

    let err = world
        .with_env(false, |e| store.reauthenticate(e, slot, &Inputs::default()))
        .unwrap_err();
    assert_eq!(err, OpenError::Locked);
    assert!(world.calls().is_empty());
}

#[test]
fn reauthenticate_refuses_below_floor_and_locks() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let pwd = Password::from_bytes(b"reauth-floor-pw1").unwrap();
    let mut store = create_desktop_pwd(&world, &mut rng, &pwd);
    let slot = store.slot_ids()[0];
    let ok = Inputs {
        password: Some(&pwd),
    };
    world.0.borrow_mut().floor.insert(store.store_id(), 5);
    world.clear_calls();
    let err = world
        .with_env(true, |e| store.reauthenticate(e, slot, &ok))
        .unwrap_err();
    assert_eq!(err, OpenError::BelowFloor);
    assert!(store.is_locked() && store.current_state_key().is_err());
    assert_eq!(world.calls(), vec!["floor.read"]);
}

#[test]
fn reauthenticate_refuses_unreadable_floor_and_locks() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let pwd = Password::from_bytes(b"reauth-floor-pw2").unwrap();
    let mut store = create_desktop_pwd(&world, &mut rng, &pwd);
    let slot = store.slot_ids()[0];
    let ok = Inputs {
        password: Some(&pwd),
    };
    world.set_fail_floor_read(Some(FloorError::Unavailable));
    world.clear_calls();
    let err = world
        .with_env(true, |e| store.reauthenticate(e, slot, &ok))
        .unwrap_err();
    assert_eq!(err, OpenError::FloorUnreadable(FloorError::Unavailable));
    assert!(store.is_locked() && store.current_state_key().is_err());
    assert_eq!(world.calls(), vec!["floor.read"]);
}

#[test]
fn reauthenticate_refuses_changed_keyring_and_locks() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let (mut store, slot) = create_phone_pin(&world, &mut rng);
    world.0.borrow_mut().volatile_keyring = Some(b"OFKR-other".to_vec());
    world.clear_calls();
    let err = world
        .with_env(false, |e| store.reauthenticate(e, slot, &Inputs::default()))
        .unwrap_err();
    assert_eq!(err, OpenError::KeyringChanged);
    assert!(store.is_locked() && store.current_state_key().is_err());
    assert_eq!(world.calls(), vec!["root.read_keyring"]);
}

#[test]
fn reauthenticate_refuses_keyring_read_error_and_locks() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let (mut store, slot) = create_phone_pin(&world, &mut rng);
    world.clear_calls();
    world.set_fail_once_at(Some(0));
    let err = world
        .with_env(false, |e| store.reauthenticate(e, slot, &Inputs::default()))
        .unwrap_err();
    world.set_fail_once_at(None);
    assert!(matches!(err, OpenError::Io(_)));
    assert!(store.is_locked() && store.current_state_key().is_err());
    assert_eq!(world.calls(), vec!["root.read_keyring"]);
}
