//! Cross-add wrap replay and change error-path coverage.

use super::tests::{open_phone, reauth_phone};
use super::tests_stale::{create_phone, disk, pin_slot};
use super::{ChangeError, NewFactor, NewSlot, Rekey, SlotConfigError};
use crate::fakes::{FakeWorld, ScriptedEntropy};
use crate::format::{Keyring, Platform, MAX_SLOTS};
use crate::keys::SlotId;
use crate::open::{Inputs, MissingFloor, OpenError};
use crate::password::{Password, PasswordError};
use crate::store::Store;

fn splice_old_wrap(store: &Store, s1: SlotId, old_rec: &crate::SlotRecord) -> Keyring {
    let mut slots = store.keyring().slots().to_vec();
    let slot1 = slots.iter_mut().find(|s| s.id == s1).expect("slot 1");
    slot1.enc = old_rec.enc;
    slot1.ct = old_rec.ct;
    let raw = Keyring::from_parts(
        store.keyring().header().clone(),
        slots,
        store.keyring().sealed_slot_set().to_vec(),
    )
    .to_bytes();
    Keyring::parse(&raw, Platform::Phone).expect("replayed wrap parses")
}

#[test]
fn wrap_moved_from_older_generation_across_add_fails_to_open() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let s1 = create_phone(&world, &mut rng);
    let (mut store, fresh) = open_phone(&world, s1, None);
    let old_rec = store.keyring().slots()[0].clone();
    let fp = NewSlot {
        factors: &[NewFactor::Fingerprint],
    };
    world
        .with_env(false, |env| store.add(env, &mut rng, fresh, &fp))
        .expect("add slot");
    let parsed = splice_old_wrap(&store, s1, &old_rec);
    world.0.borrow_mut().volatile_keyring = Some(parsed.to_bytes());
    let err = world
        .with_env(false, |env| {
            Store::open(env, &parsed, s1, &Inputs::default(), MissingFloor::Refuse)
        })
        .unwrap_err();
    assert_eq!(err, OpenError::WrapFailed);
}

#[test]
fn add_at_sixteen_slots_refuses_with_too_many_slots() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let s1 = create_phone(&world, &mut rng);
    let (mut store, _) = open_phone(&world, s1, None);
    for _ in 1..MAX_SLOTS {
        let fresh = reauth_phone(&world, &mut store, s1, None);
        world
            .with_env(false, |env| store.add(env, &mut rng, fresh, &pin_slot()))
            .expect("add up to 16 slots");
    }
    assert_eq!(store.slot_ids().len(), MAX_SLOTS);
    let fresh = reauth_phone(&world, &mut store, s1, None);
    let before = disk(&world);
    let err = world
        .with_env(false, |env| store.add(env, &mut rng, fresh, &pin_slot()))
        .unwrap_err();
    assert_eq!(err, ChangeError::TooManySlots);
    assert_eq!(disk(&world), before);
}

#[test]
fn remove_and_replace_of_unknown_slot_refuse_with_slot_not_found() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let s1 = create_phone(&world, &mut rng);
    let (mut store, fresh1) = open_phone(&world, s1, None);
    let fresh2 = reauth_phone(&world, &mut store, s1, None);
    let unknown = SlotId::new([0xff; 16]);
    let before = disk(&world);

    let rem = world
        .with_env(false, |env| {
            store.remove(env, &mut rng, fresh1, unknown, &[s1])
        })
        .unwrap_err();
    let rep = world
        .with_env(false, |env| {
            store.replace(env, &mut rng, fresh2, unknown, &pin_slot())
        })
        .unwrap_err();
    assert_eq!(rem, ChangeError::SlotNotFound);
    assert_eq!(rep, ChangeError::SlotNotFound);
    assert_eq!(disk(&world), before);
}

fn assert_invalid_new_slot(factors: &[NewFactor<'_>], want: SlotConfigError) {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let err = world
        .with_env(false, |env| {
            Store::create(env, &mut rng, Platform::Phone, &NewSlot { factors })
        })
        .unwrap_err();
    assert_eq!(err, ChangeError::InvalidSlot(want));
    assert!(world.calls().is_empty());
}

#[test]
fn invalid_new_slot_counts_and_duplicate_kinds_refuse_before_any_call() {
    let pwd = Password::from_bytes(b"dup-factor-pass").unwrap();
    let eight = [
        NewFactor::PhonePin,
        NewFactor::PhonePin,
        NewFactor::PhonePin,
        NewFactor::PhonePin,
        NewFactor::PhonePin,
        NewFactor::PhonePin,
        NewFactor::PhonePin,
        NewFactor::PhonePin,
    ];
    let dup_pwd = [
        NewFactor::Password {
            typed: &pwd,
            retyped: &pwd,
        },
        NewFactor::Password {
            typed: &pwd,
            retyped: &pwd,
        },
    ];
    let dup_pin = [NewFactor::PhonePin, NewFactor::PhonePin];
    let dup_fp = [NewFactor::Fingerprint, NewFactor::Fingerprint];
    assert_invalid_new_slot(&[], SlotConfigError::BadFactorCount);
    assert_invalid_new_slot(&eight, SlotConfigError::BadFactorCount);
    assert_invalid_new_slot(&dup_pin, SlotConfigError::DuplicateFactorKind);
    assert_invalid_new_slot(&dup_fp, SlotConfigError::DuplicateFactorKind);
    assert_invalid_new_slot(&dup_pwd, SlotConfigError::DuplicateFactorKind);
}

#[test]
fn replace_and_requested_rekey_with_stale_fresh_refuse() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let s1 = create_phone(&world, &mut rng);
    let (mut store, stale1) = open_phone(&world, s1, None);
    let stale2 = reauth_phone(&world, &mut store, s1, None);
    let stale3 = reauth_phone(&world, &mut store, s1, None);
    world
        .with_env(false, |env| store.rekey(env, &mut rng, Rekey::Monthly))
        .unwrap();
    let before = disk(&world);

    let r1 = world.with_env(false, |e| {
        store.replace(e, &mut rng, stale1, s1, &pin_slot())
    });
    let r2 = world.with_env(false, |e| {
        store.rekey(e, &mut rng, Rekey::Requested(stale2))
    });
    let r3 = world.with_env(false, |e| {
        store.rekey(e, &mut rng, Rekey::DateRecovery(stale3))
    });
    assert_eq!(r1, Err(ChangeError::StaleFresh));
    assert_eq!(r2, Err(ChangeError::StaleFresh));
    assert_eq!(r3, Err(ChangeError::StaleFresh));
    assert_eq!(disk(&world), before);
}

fn short_password() -> Password {
    let mut short = Password::new();
    for &byte in b"short" {
        short.push(byte).expect("printable ASCII");
    }
    short
}

fn short_retyped_factors<'a>(typed: &'a Password, short: &'a Password) -> [NewFactor<'a>; 2] {
    [
        NewFactor::PhonePin,
        NewFactor::Password {
            typed,
            retyped: short,
        },
    ]
}

#[test]
fn too_short_retyped_password_refuses_before_creating_any_key_or_state() {
    let typed = Password::from_bytes(b"valid-password-1").unwrap();
    let short = short_password();
    let factors = short_retyped_factors(&typed, &short);
    let spec = NewSlot { factors: &factors };
    let want = ChangeError::InvalidSlot(SlotConfigError::Password(PasswordError::TooShort));

    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let create_err = world
        .with_env(false, |e| {
            Store::create(e, &mut rng, Platform::Phone, &spec)
        })
        .unwrap_err();
    assert_eq!(create_err, want);
    assert!(world.calls().is_empty());
    assert!(world.0.borrow().keystore.is_empty());
    assert!(world.0.borrow().states.is_empty());
}

#[test]
fn too_short_retyped_password_on_add_and_replace_makes_no_calls() {
    let typed = Password::from_bytes(b"valid-password-1").unwrap();
    let short = short_password();
    let factors = short_retyped_factors(&typed, &short);
    let spec = NewSlot { factors: &factors };
    let want = ChangeError::InvalidSlot(SlotConfigError::Password(PasswordError::TooShort));

    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let s1 = create_phone(&world, &mut rng);
    let (mut store, f1) = open_phone(&world, s1, None);
    let f2 = reauth_phone(&world, &mut store, s1, None);
    let before = disk(&world);
    world.clear_calls();

    assert_eq!(
        world.with_env(false, |e| store.add(e, &mut rng, f1, &spec)),
        Err(want)
    );
    assert_eq!(
        world.with_env(false, |e| store.replace(e, &mut rng, f2, s1, &spec)),
        Err(want)
    );
    assert!(world.calls().is_empty());
    assert_eq!(disk(&world), before);
}
