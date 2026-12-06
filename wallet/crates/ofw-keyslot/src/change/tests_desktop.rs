use super::{ChangeError, NewFactor, NewSlot, Rekey, SlotConfigError};
use crate::fakes::{FakeWorld, ScriptedEntropy};
use crate::format::{Keyring, Platform};
use crate::open::Inputs;
use crate::password::{Password, PasswordError};
use crate::store::Store;

fn reauth_desk(
    world: &FakeWorld,
    store: &mut Store,
    slot: crate::SlotId,
    pwd: &Password,
) -> crate::Fresh {
    let inputs = Inputs {
        password: Some(pwd),
    };
    world
        .with_env(true, |env| store.reauthenticate(env, slot, &inputs))
        .expect("desktop reauthenticate")
}

fn pwd_slot(pwd: &Password) -> [NewFactor<'_>; 1] {
    [NewFactor::Password {
        typed: pwd,
        retyped: pwd,
    }]
}

fn create_desk(world: &FakeWorld, rng: &mut ScriptedEntropy, pwd: &Password) -> Store {
    let factors = pwd_slot(pwd);
    let spec = NewSlot { factors: &factors };
    world
        .with_env(true, |env| {
            Store::create(env, rng, Platform::Desktop, &spec)
        })
        .expect("create desktop")
}

#[test]
fn desktop_create_refuses_phone_factors_and_short_passwords() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let pin = NewSlot {
        factors: &[NewFactor::PhonePin],
    };
    let e1 = world.with_env(true, |e| {
        Store::create(e, &mut rng, Platform::Desktop, &pin)
    });
    assert_eq!(
        e1.unwrap_err(),
        ChangeError::InvalidSlot(SlotConfigError::DisallowedFactor)
    );

    let short = Password::new();
    let factors = pwd_slot(&short);
    let spec = NewSlot { factors: &factors };
    let e2 = world.with_env(true, |e| {
        Store::create(e, &mut rng, Platform::Desktop, &spec)
    });
    assert_eq!(
        e2.unwrap_err(),
        ChangeError::InvalidSlot(SlotConfigError::Password(PasswordError::TooShort))
    );
}

#[test]
fn desktop_lifecycle_raises_floor_and_enforces_remove_refusals() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let pwd1 = Password::from_bytes(b"desktop-pass-11").unwrap();
    let pwd2 = Password::from_bytes(b"desktop-pass-22").unwrap();
    let mut store = create_desk(&world, &mut rng, &pwd1);
    let s1 = store.slot_ids()[0];
    assert_eq!(world.0.borrow().floor.get(&store.store_id()), Some(&1));

    let f1 = reauth_desk(&world, &mut store, s1, &pwd1);
    let last = world.with_env(true, |e| store.remove(e, &mut rng, f1, s1, &[s1]));
    assert_eq!(last, Err(ChangeError::LastSlot));

    let fa = reauth_desk(&world, &mut store, s1, &pwd1);
    let stale = reauth_desk(&world, &mut store, s1, &pwd1);
    let f2 = pwd_slot(&pwd2);
    let spec2 = NewSlot { factors: &f2 };
    let s2 = world
        .with_env(true, |e| store.add(e, &mut rng, fa, &spec2))
        .unwrap();
    assert_eq!(world.0.borrow().floor.get(&store.store_id()), Some(&2));

    let st = world.with_env(true, |e| store.remove(e, &mut rng, stale, s2, &[s1]));
    assert_eq!(st, Err(ChangeError::StaleFresh));
    let f3 = reauth_desk(&world, &mut store, s1, &pwd1);
    let nc = world.with_env(true, |e| store.remove(e, &mut rng, f3, s2, &[]));
    assert_eq!(nc, Err(ChangeError::NoCheckedSlotRemaining));
}

#[test]
fn desktop_refuses_change_at_generation_max() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let pwd = Password::from_bytes(b"desktop-pass-max").unwrap();
    let f1 = pwd_slot(&pwd);
    let mut store = world
        .with_env(true, |env| {
            Store::create(env, &mut rng, Platform::Desktop, &NewSlot { factors: &f1 })
        })
        .expect("create desktop");
    let mut max_header = store.keyring().header().clone();
    max_header.generation = u64::MAX;
    let fake_max_kr = Keyring::from_parts(
        max_header,
        store.keyring().slots().to_vec(),
        store.keyring().sealed_slot_set().to_vec(),
    );
    store.replace_keyring_for_test(fake_max_kr);
    assert_eq!(
        world.with_env(true, |env| store.rekey(env, &mut rng, Rekey::Monthly)),
        Err(ChangeError::GenerationMax)
    );
}
