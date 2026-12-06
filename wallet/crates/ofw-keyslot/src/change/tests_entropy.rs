use super::tests::{open_phone, reauth_phone};
use super::{ChangeCause, ChangeError, NewFactor, NewSlot, Rekey};
use crate::entropy::EntropyError;
use crate::fakes::{FakeWorld, ScriptedEntropy};
use crate::format::{Keyring, Platform};
use crate::keys::SlotId;
use crate::open::{Inputs, MissingFloor, OpenError};
use crate::password::Password;
use crate::store::Store;

fn snapshot(world: &FakeWorld) -> (Vec<String>, Vec<String>, Option<Vec<u8>>) {
    let inner = world.0.borrow();
    (
        inner.keystore.keys().cloned().collect(),
        inner.states.keys().cloned().collect(),
        inner.durable_keyring.clone(),
    )
}

fn one_pin_store() -> (FakeWorld, ScriptedEntropy, Store, SlotId) {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let pin = NewSlot {
        factors: &[NewFactor::PhonePin],
    };
    let store = world
        .with_env(false, |env| {
            Store::create(env, &mut rng, Platform::Phone, &pin)
        })
        .unwrap();
    let s1 = store.slot_ids()[0];
    (world, rng, store, s1)
}

#[test]
fn enrollment_mismatch_on_password_rolls_back() {
    let (world, mut rng, mut store, s1) = one_pin_store();
    let pwd_a = Password::from_bytes(b"first-password-1").unwrap();
    let pwd_b = Password::from_bytes(b"other-password-2").unwrap();
    let before = snapshot(&world);
    let fresh = reauth_phone(&world, &mut store, s1, None);
    let factors = [
        NewFactor::Fingerprint,
        NewFactor::Password {
            typed: &pwd_a,
            retyped: &pwd_b,
        },
    ];
    let err = world
        .with_env(false, |e| {
            store.add(e, &mut rng, fresh, &NewSlot { factors: &factors })
        })
        .unwrap_err();
    assert_eq!(
        err,
        ChangeError::NotCommitted(ChangeCause::EnrollmentFailed)
    );
    assert_eq!(snapshot(&world), before);
    assert!(world.0.borrow().volatile_temp.is_none());
}

fn baseline_create_draws(pin: &NewSlot<'_>) -> usize {
    let probe = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    probe
        .with_env(false, |env| {
            Store::create(env, &mut rng, Platform::Phone, pin)
        })
        .expect("baseline create");
    assert!(!rng.log().is_empty());
    rng.log().len()
}

fn baseline_change_draws(
    world: &FakeWorld,
    s1: SlotId,
    op: impl FnOnce(&mut Store, &mut crate::Env<'_>, &mut ScriptedEntropy, crate::Fresh),
) -> usize {
    let probe = world.snapshot();
    let (mut store, fresh) = open_phone(&probe, s1, None);
    let mut rng = ScriptedEntropy::new();
    probe.with_env(false, |env| op(&mut store, env, &mut rng, fresh));
    assert!(!rng.log().is_empty());
    rng.log().len()
}

fn sweep_create_entropy(pin: &NewSlot<'_>) {
    for draw_idx in 0..baseline_create_draws(pin) {
        let world = FakeWorld::new();
        let mut fail_rng = ScriptedEntropy::new();
        fail_rng.fail_at(draw_idx);
        let err = world
            .with_env(false, |env| {
                Store::create(env, &mut fail_rng, Platform::Phone, pin)
            })
            .unwrap_err();
        assert_eq!(
            err,
            ChangeError::NotCommitted(ChangeCause::Entropy(EntropyError))
        );
        assert!(world.0.borrow().keystore.is_empty());
        assert!(world.0.borrow().states.is_empty());
        assert!(world.0.borrow().volatile_temp.is_none());
    }
}

fn sweep_store_entropy(
    world: &FakeWorld,
    store: &mut Store,
    s1: SlotId,
    draws: usize,
    mut op: impl FnMut(
        &mut Store,
        &mut crate::Env<'_>,
        &mut ScriptedEntropy,
        crate::Fresh,
    ) -> ChangeError,
) {
    let before = snapshot(world);
    for draw_idx in 0..draws {
        let fresh = reauth_phone(world, store, s1, None);
        let mut fail_rng = ScriptedEntropy::new();
        fail_rng.fail_at(draw_idx);
        let err = world.with_env(false, |env| op(store, env, &mut fail_rng, fresh));
        assert_eq!(
            err,
            ChangeError::NotCommitted(ChangeCause::Entropy(EntropyError))
        );
        assert_eq!(snapshot(world), before);
    }
}

fn two_slot_phone_store() -> (FakeWorld, Store, SlotId, SlotId) {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let pin = NewSlot {
        factors: &[NewFactor::PhonePin],
    };
    let fp = NewSlot {
        factors: &[NewFactor::Fingerprint],
    };
    let mut store = world
        .with_env(false, |env| {
            Store::create(env, &mut rng, Platform::Phone, &pin)
        })
        .unwrap();
    let s1 = store.slot_ids()[0];
    let fresh = reauth_phone(&world, &mut store, s1, None);
    let s2 = world
        .with_env(false, |env| store.add(env, &mut rng, fresh, &fp))
        .unwrap();
    (world, store, s1, s2)
}

#[test]
fn entropy_failure_at_every_draw_of_create_and_add_leaves_no_leftovers() {
    let pin = NewSlot {
        factors: &[NewFactor::PhonePin],
    };
    let fp = NewSlot {
        factors: &[NewFactor::Fingerprint],
    };
    sweep_create_entropy(&pin);
    let (world, mut store, s1, s2) = two_slot_phone_store();
    let draws = baseline_change_draws(&world, s1, |s, e, r, f| {
        s.add(e, r, f, &fp).unwrap();
    });
    sweep_store_entropy(&world, &mut store, s1, draws, |s, e, r, f| {
        s.add(e, r, f, &fp).unwrap_err()
    });
    let _ = open_phone(&world, s1, None);
    let _ = open_phone(&world, s2, None);
}

#[test]
fn entropy_failure_at_every_draw_of_rekey_ops_leaves_no_leftovers() {
    let fp = NewSlot {
        factors: &[NewFactor::Fingerprint],
    };
    let (world, mut store, s1, s2) = two_slot_phone_store();
    let rem = baseline_change_draws(&world, s1, |s, e, r, f| {
        s.remove(e, r, f, s2, &[s1]).unwrap();
    });
    let rep = baseline_change_draws(&world, s1, |s, e, r, f| {
        s.replace(e, r, f, s2, &fp).unwrap();
    });
    let rek = baseline_change_draws(&world, s1, |s, e, r, _| {
        s.rekey(e, r, Rekey::Monthly).unwrap();
    });
    sweep_store_entropy(&world, &mut store, s1, rem, |s, e, r, f| {
        s.remove(e, r, f, s2, &[s1]).unwrap_err()
    });
    sweep_store_entropy(&world, &mut store, s1, rep, |s, e, r, f| {
        s.replace(e, r, f, s2, &fp).unwrap_err()
    });
    sweep_store_entropy(&world, &mut store, s1, rek, |s, e, r, _| {
        s.rekey(e, r, Rekey::Monthly).unwrap_err()
    });
}

fn pwd_factor(pwd: &Password) -> [NewFactor<'_>; 1] {
    [NewFactor::Password {
        typed: pwd,
        retyped: pwd,
    }]
}

fn build_removed_slot_fixture() -> (FakeWorld, Store, Keyring, SlotId, Password) {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let pwd_a = Password::from_bytes(b"slot-alpha-1234").unwrap();
    let pwd_b = Password::from_bytes(b"slot-beta-56789").unwrap();
    let (fa, fb) = (pwd_factor(&pwd_a), pwd_factor(&pwd_b));
    let mut store = world
        .with_env(false, |e| {
            Store::create(e, &mut rng, Platform::Phone, &NewSlot { factors: &fa })
        })
        .unwrap();
    let s1 = store.slot_ids()[0];
    let f1 = reauth_phone(&world, &mut store, s1, Some(&pwd_a));
    let s2 = world
        .with_env(false, |e| {
            store.add(e, &mut rng, f1, &NewSlot { factors: &fb })
        })
        .unwrap();
    let old_kr = store.keyring().clone();
    let f2 = reauth_phone(&world, &mut store, s1, Some(&pwd_a));
    world
        .with_env(false, |e| store.remove(e, &mut rng, f2, s2, &[s1]))
        .unwrap();
    (world, store, old_kr, s2, pwd_b)
}

fn splice_removed_slot(store: &Store, removed_rec: crate::SlotRecord) -> Keyring {
    let mut slots = store.keyring().slots().to_vec();
    slots.push(removed_rec);
    slots.sort_by_key(|s| s.id);
    let mut hdr = store.keyring().header().clone();
    hdr.slot_count = 2;
    Keyring::from_parts(hdr, slots, store.keyring().sealed_slot_set().to_vec())
}

#[test]
fn old_copy_and_spliced_removed_slot_fail_after_rekey() {
    let (world, store, old_kr, s2, pwd_b) = build_removed_slot_fixture();
    let removed_rec = old_kr.slots().iter().find(|s| s.id == s2).unwrap().clone();
    let inputs = Inputs {
        password: Some(&pwd_b),
    };
    world.0.borrow_mut().volatile_keyring = Some(old_kr.to_bytes());
    let err = world
        .with_env(false, |env| {
            Store::open(env, &old_kr, s2, &inputs, MissingFloor::Refuse)
        })
        .unwrap_err();
    assert!(matches!(err, OpenError::BindingKey(_)));

    let spliced = splice_removed_slot(&store, removed_rec);
    world.0.borrow_mut().volatile_keyring = Some(spliced.to_bytes());
    let err = world
        .with_env(false, |env| {
            Store::open(env, &spliced, s2, &inputs, MissingFloor::Refuse)
        })
        .unwrap_err();
    assert_eq!(err, OpenError::WrapFailed);
}
