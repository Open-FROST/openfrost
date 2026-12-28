//! Desktop version-floor read checks during unlock and enrollment.

use super::tests_helpers::{build_desktop_keyring, build_phone_keyring};
use super::{Inputs, MissingFloor, OpenError};
use crate::change::{ChangeError, NewFactor, NewSlot, Rekey};
use crate::cleanup::CleanupError;
use crate::fakes::{FakeWorld, ScriptedEntropy};
use crate::format::Platform;
use crate::keys::StoreId;
use crate::password::Password;
use crate::platform::{state_dir_name, FloorError, VersionFloor};
use crate::store::{Locked, Store};

#[test]
fn unreadable_floor_refuses_before_any_factor_call() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let pwd = Password::from_bytes(b"desktop-floor-1").unwrap();
    let (kr, slot_id, _) = build_desktop_keyring(&mut rng, &pwd, 3);
    world.set_fail_floor_read(Some(FloorError::Unavailable));
    world.clear_calls();

    for missing in [MissingFloor::Refuse, MissingFloor::Accept] {
        let err = world
            .with_env(true, |env| {
                Store::open(env, &kr, slot_id, &Inputs::default(), missing)
            })
            .unwrap_err();
        assert_eq!(err, OpenError::FloorUnreadable(FloorError::Unavailable));
    }
    assert_eq!(world.calls(), vec!["floor.read", "floor.read"]);
}

#[test]
fn below_floor_refuses_before_any_factor_call() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let pwd = Password::from_bytes(b"desktop-floor-2").unwrap();
    let (kr, slot_id, _) = build_desktop_keyring(&mut rng, &pwd, 3);
    world.0.borrow_mut().floor.insert(kr.header().store_id, 4);
    world.clear_calls();

    let err = world
        .with_env(true, |env| {
            Store::open(env, &kr, slot_id, &Inputs::default(), MissingFloor::Accept)
        })
        .unwrap_err();
    assert_eq!(err, OpenError::BelowFloor);
    assert_eq!(world.calls(), vec!["floor.read"]);
}

#[test]
fn missing_floor_refuses_unless_accepted() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let pwd = Password::from_bytes(b"desktop-floor-3").unwrap();
    let (kr, slot_id, _) = build_desktop_keyring(&mut rng, &pwd, 3);
    let raw = kr.to_bytes();
    world.0.borrow_mut().volatile_keyring = Some(raw.clone());
    world.0.borrow_mut().durable_keyring = Some(raw);

    let err = world
        .with_env(true, |env| {
            Store::open(env, &kr, slot_id, &Inputs::default(), MissingFloor::Refuse)
        })
        .unwrap_err();
    assert_eq!(err, OpenError::FloorMissing);

    let inputs = Inputs {
        password: Some(&pwd),
    };
    let (store, _) = world
        .with_env(true, |env| {
            Store::open(env, &kr, slot_id, &inputs, MissingFloor::Accept)
        })
        .expect("accepted missing floor opens");
    assert_eq!(store.generation(), 3);
    assert_eq!(world.0.borrow().floor.get(&store.store_id()), Some(&3));
}

#[test]
fn desktop_without_keychain_opens_without_floor() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let pwd = Password::from_bytes(b"desktop-floor-4").unwrap();
    let (kr, slot_id, _) = build_desktop_keyring(&mut rng, &pwd, 3);
    let raw = kr.to_bytes();
    world.0.borrow_mut().volatile_keyring = Some(raw.clone());
    world.0.borrow_mut().durable_keyring = Some(raw);
    world.set_fail_floor_read(Some(FloorError::Io));
    world.clear_calls();

    let inputs = Inputs {
        password: Some(&pwd),
    };
    let (store, _) = world
        .with_env(false, |env| {
            Store::open(env, &kr, slot_id, &inputs, MissingFloor::Refuse)
        })
        .expect("no keychain opens");
    assert_eq!(store.generation(), 3);
    assert!(!world.calls().contains(&"floor.read"));
    assert!(!world.calls().contains(&"floor.raise"));
}

#[test]
fn phone_open_ignores_floor_backend() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let pwd = Password::from_bytes(b"phone-floor-test").unwrap();
    let (kr, slot_id, _) = build_phone_keyring(&world, &mut rng, &pwd);
    world.set_fail_floor_read(Some(FloorError::Unavailable));
    world.clear_calls();

    let inputs = Inputs {
        password: Some(&pwd),
    };
    let (store, _) = world
        .with_env(true, |env| {
            Store::open(env, &kr, slot_id, &inputs, MissingFloor::Refuse)
        })
        .expect("phone open skips floor");
    assert_eq!(store.generation(), kr.header().generation);
    assert!(!world.calls().contains(&"floor.read"));
}

fn create_desktop_one(world: &FakeWorld, rng: &mut ScriptedEntropy, pwd: &Password) -> Store {
    let f = [NewFactor::Password {
        typed: pwd,
        retyped: pwd,
    }];
    world
        .with_env(true, |e| {
            Store::create(e, rng, Platform::Desktop, &NewSlot { factors: &f })
        })
        .expect("create desktop")
}

#[test]
fn enrollment_round_trip_does_not_consult_floor() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let pwd = Password::from_bytes(b"enroll-floor-ok").unwrap();
    let store = create_desktop_one(&world, &mut rng, &pwd);
    let calls = world.calls();
    let reads: Vec<usize> = calls
        .iter()
        .enumerate()
        .filter_map(|(i, c)| (*c == "floor.read").then_some(i))
        .collect();
    let write_idx = calls.iter().position(|c| *c == "states.write").unwrap();
    let temp_idx = calls.iter().position(|c| *c == "root.write_temp").unwrap();
    assert!(reads.len() == 2 && reads[0] < write_idx && reads[1] + 2 == temp_idx);

    world.set_fail_floor_read(Some(FloorError::Unavailable));
    world.clear_calls();
    let inp = Inputs {
        password: Some(&pwd),
    };
    world
        .with_env(true, |e| {
            let (id, binding) = (store.slot_ids()[0], store.binding_key());
            Store::open_without_floor(e, store.keyring(), id, &inp, binding)
        })
        .expect("enrollment round trip skips floor");
    assert!(!world.calls().contains(&"floor.read"));
}

#[test]
fn floor_raise_never_lowers_an_existing_floor() {
    let world = FakeWorld::new();
    let (_, _, _, mut floor) = world.handles();
    let store = StoreId::new([0x42; 16]);

    floor.raise(&store, 5).expect("initial raise");
    assert_eq!(floor.read(&store), Ok(Some(5)));

    floor.raise(&store, 3).expect("lower raise is a no-op");
    assert_eq!(floor.read(&store), Ok(Some(5)));

    floor.raise(&store, 7).expect("higher raise advances floor");
    assert_eq!(floor.read(&store), Ok(Some(7)));
}

fn desktop_state_snapshot(world: &FakeWorld) -> (Option<Vec<u8>>, Vec<String>, Option<u64>) {
    let inner = world.0.borrow();
    (
        inner.volatile_keyring.clone(),
        inner.states.keys().cloned().collect(),
        inner.floor.values().next().copied(),
    )
}

fn setup_session_behind_floor() -> (FakeWorld, ScriptedEntropy, Store, crate::Fresh, Password) {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let pwd = Password::from_bytes(b"floor-race-pass1").unwrap();
    let mut stale = create_desktop_one(&world, &mut rng, &pwd);
    let slot = stale.slot_ids()[0];
    let inputs = Inputs {
        password: Some(&pwd),
    };
    let fresh = world
        .with_env(true, |e| stale.reauthenticate(e, slot, &inputs))
        .expect("reauth desktop");
    let snap = world.snapshot();
    let (mut current, _) = snap
        .with_env(true, |e| {
            Store::open(e, stale.keyring(), slot, &inputs, MissingFloor::Refuse)
        })
        .expect("open desktop snapshot");
    snap.with_env(true, |e| current.rekey(e, &mut rng, Rekey::Monthly))
        .expect("other session advances to gen 2 and floor 2");
    // Keep gen 1's keyring on disk so matches_disk passes while the floor sits at gen 2.
    world.0.borrow_mut().floor = snap.0.borrow().floor.clone();
    world.0.borrow_mut().states = snap.0.borrow().states.clone();
    (world, rng, stale, fresh, pwd)
}

#[test]
fn desktop_store_behind_floor_refuses_rekey_locks_and_leaves_disk_unchanged() {
    let (world, mut rng, mut stale, _, _) = setup_session_behind_floor();
    let before = desktop_state_snapshot(&world);
    let err = world
        .with_env(true, |e| stale.rekey(e, &mut rng, Rekey::Monthly))
        .unwrap_err();
    assert_eq!(err, ChangeError::BelowFloor);
    assert!(stale.is_locked());
    assert_eq!(stale.current_state_key().err(), Some(Locked));
    assert_eq!(desktop_state_snapshot(&world), before);
}

#[test]
fn desktop_store_behind_floor_refuses_cleanup_locks_and_deletes_nothing() {
    let (world, _, mut stale, _, _) = setup_session_behind_floor();
    let before = desktop_state_snapshot(&world);
    let err = world.with_env(true, |e| stale.cleanup(e)).unwrap_err();
    assert_eq!(err, CleanupError::BelowFloor);
    assert!(stale.is_locked());
    assert_eq!(stale.current_state_key().err(), Some(Locked));
    assert_eq!(desktop_state_snapshot(&world), before);
}

#[test]
fn desktop_store_behind_floor_refuses_add_and_locks() {
    let (world, mut rng, mut stale, fresh, pwd) = setup_session_behind_floor();
    let before = desktop_state_snapshot(&world);
    let spec = NewSlot {
        factors: &[NewFactor::Password {
            typed: &pwd,
            retyped: &pwd,
        }],
    };
    let err = world
        .with_env(true, |e| stale.add(e, &mut rng, fresh, &spec))
        .unwrap_err();
    assert_eq!(err, ChangeError::BelowFloor);
    assert!(stale.is_locked());
    assert_eq!(desktop_state_snapshot(&world), before);
}

#[test]
fn unreadable_floor_refuses_desktop_rekey_and_cleanup_and_locks() {
    let (world1, world2) = (FakeWorld::new(), FakeWorld::new());
    let mut rng = ScriptedEntropy::new();
    let pwd = Password::from_bytes(b"unreadable-flr-1").unwrap();
    let mut store1 = create_desktop_one(&world1, &mut rng, &pwd);
    let mut store2 = create_desktop_one(&world2, &mut rng, &pwd);
    for w in [&world1, &world2] {
        w.insert_dummy_state(&state_dir_name(9));
        w.set_fail_floor_read(Some(FloorError::Unavailable));
    }
    let (before1, before2) = (
        desktop_state_snapshot(&world1),
        desktop_state_snapshot(&world2),
    );

    let rekey_err = world1
        .with_env(true, |e| store1.rekey(e, &mut rng, Rekey::Monthly))
        .unwrap_err();
    assert_eq!(
        rekey_err,
        ChangeError::FloorUnreadable(FloorError::Unavailable)
    );
    assert!(store1.is_locked() && desktop_state_snapshot(&world1) == before1);

    let clean_err = world2.with_env(true, |e| store2.cleanup(e)).unwrap_err();
    assert_eq!(clean_err, CleanupError::Floor(FloorError::Unavailable));
    assert!(store2.is_locked() && desktop_state_snapshot(&world2) == before2);
}
