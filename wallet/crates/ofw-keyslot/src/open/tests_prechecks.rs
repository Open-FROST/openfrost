//! Pre-factor validation checks in [`Store::open`]: password validation and disk-keyring match.

use super::tests_helpers::build_phone_keyring;
use super::{Inputs, MissingFloor, OpenError};
use crate::fakes::{FakeWorld, ScriptedEntropy};
use crate::password::{Password, PasswordError};
use crate::store::Store;

#[test]
fn too_short_password_refuses_before_any_keystore_call() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let good = Password::from_bytes(b"valid-password-1").unwrap();
    let (kr, slot_id, _) = build_phone_keyring(&world, &mut rng, &good);
    let mut short = Password::new();
    for &byte in b"short" {
        short.push(byte).expect("printable ASCII");
    }
    let inputs = Inputs {
        password: Some(&short),
    };
    world.clear_calls();

    let err = world
        .with_env(false, |env| {
            Store::open(env, &kr, slot_id, &inputs, MissingFloor::Refuse)
        })
        .unwrap_err();

    assert_eq!(err, OpenError::Password(PasswordError::TooShort));
    assert!(world.calls().is_empty());
}

#[test]
fn stale_keyring_passed_to_open_refuses_without_factor_or_binding_calls() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let pin = crate::NewSlot {
        factors: &[crate::NewFactor::PhonePin],
    };
    let mut store = world
        .with_env(false, |e| {
            Store::create(e, &mut rng, crate::Platform::Phone, &pin)
        })
        .expect("create phone");
    let old_kr = store.keyring().clone();
    let slot = store.slot_ids()[0];
    world
        .with_env(false, |e| store.rekey(e, &mut rng, crate::Rekey::Monthly))
        .expect("advance to gen 2");

    world.clear_calls();
    let err = world
        .with_env(false, |e| {
            Store::open(e, &old_kr, slot, &Inputs::default(), MissingFloor::Refuse)
        })
        .unwrap_err();

    assert_eq!(err, OpenError::KeyringChanged);
    assert_eq!(world.calls(), vec!["root.read_keyring"]);
}

#[test]
fn unreadable_keyring_passed_to_open_refuses_with_io_before_factors() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let pin = crate::NewSlot {
        factors: &[crate::NewFactor::PhonePin],
    };
    let store = world
        .with_env(false, |e| {
            Store::create(e, &mut rng, crate::Platform::Phone, &pin)
        })
        .expect("create phone");
    let (kr, slot) = (store.keyring().clone(), store.slot_ids()[0]);

    world.clear_calls();
    world.set_fail_once_at(Some(0));
    let err = world
        .with_env(false, |e| {
            Store::open(e, &kr, slot, &Inputs::default(), MissingFloor::Refuse)
        })
        .unwrap_err();
    world.set_fail_once_at(None);

    assert!(matches!(err, OpenError::Io(_)));
    assert_eq!(world.calls(), vec!["root.read_keyring"]);
}

fn probe_desktop_create(
    rng: &ScriptedEntropy,
    pwd: &Password,
) -> (crate::StoreId, Vec<&'static str>) {
    let probe = FakeWorld::new();
    let f = [crate::NewFactor::Password {
        typed: pwd,
        retyped: pwd,
    }];
    let store = probe
        .with_env(true, |e| {
            Store::create(
                e,
                &mut rng.clone(),
                crate::Platform::Desktop,
                &crate::NewSlot { factors: &f },
            )
        })
        .expect("probe desktop create");
    (store.store_id(), probe.calls())
}

fn assert_nothing_on_disk(world: &FakeWorld) {
    let inner = world.0.borrow();
    assert!(inner.volatile_keyring.is_none());
    assert!(inner.volatile_temp.is_none());
    assert!(inner.states.is_empty());
}

#[test]
fn desktop_create_refuses_unreadable_floor_with_nothing_on_disk() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let pwd = Password::from_bytes(b"create-floor-err").unwrap();
    let f = [crate::NewFactor::Password {
        typed: &pwd,
        retyped: &pwd,
    }];
    let spec = crate::NewSlot { factors: &f };
    world.set_fail_floor_read(Some(crate::FloorError::Unavailable));
    let err = world
        .with_env(true, |e| {
            Store::create(e, &mut rng, crate::Platform::Desktop, &spec)
        })
        .unwrap_err();
    assert_eq!(
        err,
        crate::ChangeError::FloorUnreadable(crate::FloorError::Unavailable)
    );
    assert!(!world.calls().contains(&"states.write"));
    assert_nothing_on_disk(&world);
}

#[test]
fn desktop_create_refuses_present_floor_with_nothing_on_disk() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let pwd = Password::from_bytes(b"create-floor-has").unwrap();
    let (store_id, _) = probe_desktop_create(&rng, &pwd);
    let f = [crate::NewFactor::Password {
        typed: &pwd,
        retyped: &pwd,
    }];
    let spec = crate::NewSlot { factors: &f };
    world.0.borrow_mut().floor.insert(store_id, 1);

    let err = world
        .with_env(true, |e| {
            Store::create(e, &mut rng, crate::Platform::Desktop, &spec)
        })
        .unwrap_err();
    assert_eq!(err, crate::ChangeError::BelowFloor);
    assert!(!world.calls().contains(&"states.write"));
    assert_nothing_on_disk(&world);
}

#[test]
fn desktop_create_refuses_pre_commit_present_floor_and_rolls_back() {
    let mut rng = ScriptedEntropy::new();
    let pwd = Password::from_bytes(b"create-floor-pre").unwrap();
    let (store_id, calls) = probe_desktop_create(&rng, &pwd);
    let second_read = calls
        .iter()
        .position(|c| *c == "root.write_temp")
        .expect("write_temp")
        - 2;
    let f = [crate::NewFactor::Password {
        typed: &pwd,
        retyped: &pwd,
    }];
    let spec = crate::NewSlot { factors: &f };
    let world = FakeWorld::new();
    world.set_swap_at(Some(crate::fakes::WorldSwap {
        at: second_read,
        floor: Some((store_id, 1)),
        ..Default::default()
    }));
    let err = world
        .with_env(true, |e| {
            Store::create(e, &mut rng, crate::Platform::Desktop, &spec)
        })
        .unwrap_err();
    assert_eq!(err, crate::ChangeError::BelowFloor);
    assert_nothing_on_disk(&world);
}

#[test]
fn desktop_create_refuses_pre_commit_unreadable_floor_and_rolls_back() {
    let mut rng = ScriptedEntropy::new();
    let pwd = Password::from_bytes(b"create-floor-io1").unwrap();
    let (_, calls) = probe_desktop_create(&rng, &pwd);
    let second_read = calls
        .iter()
        .position(|c| *c == "root.write_temp")
        .expect("write_temp")
        - 2;
    let f = [crate::NewFactor::Password {
        typed: &pwd,
        retyped: &pwd,
    }];
    let spec = crate::NewSlot { factors: &f };
    let world = FakeWorld::new();
    world.set_fail_once_at(Some(second_read));
    let err = world
        .with_env(true, |e| {
            Store::create(e, &mut rng, crate::Platform::Desktop, &spec)
        })
        .unwrap_err();
    world.set_fail_once_at(None);
    assert_eq!(
        err,
        crate::ChangeError::FloorUnreadable(crate::FloorError::Io)
    );
    assert_nothing_on_disk(&world);
}
