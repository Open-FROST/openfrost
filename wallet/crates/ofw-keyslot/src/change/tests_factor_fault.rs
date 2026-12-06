//! Keystore answers that leave bytes unwritten, or come back blank, never seal or open a slot.

use super::tests::open_phone;
use super::tests_stale::{create_phone, disk};
use super::{ChangeCause, ChangeError, NewFactor, NewSlot, Rekey};
use crate::fakes::{FakeWorld, ScriptedEntropy};
use crate::open::{Inputs, MissingFloor, OpenError};
use crate::platform::{KeyError, BIND_ALIAS_PREFIX, FACTOR_ALIAS_PREFIX};
use crate::store::{start, Start, Store};

/// Replaces the only slot with a new `factor` slot while every answer on aliases that start with
/// `prefix` writes only `written` leading bytes, and returns the change's result.
fn replace_with_short_answers(
    factor: NewFactor<'static>,
    prefix: &'static str,
    written: usize,
) -> Result<crate::SlotId, ChangeError> {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let s1 = create_phone(&world, &mut rng);
    let (mut store, fresh) = open_phone(&world, s1, None);
    let before = disk(&world);
    let factors = [factor];
    world.0.borrow_mut().short_answer = Some((prefix, written));
    let res = world.with_env(false, |e| {
        store.replace(e, &mut rng, fresh, s1, &NewSlot { factors: &factors })
    });
    world.0.borrow_mut().short_answer = None;
    if res.is_err() {
        assert_eq!(disk(&world), before, "{prefix} {written}: {res:?}");
        assert_eq!(open_phone(&world, s1, None).0.generation(), 1);
    }
    res
}

#[test]
fn unwritten_factor_answers_refuse_replacing_the_only_slot() {
    for factor in [NewFactor::PhonePin, NewFactor::Fingerprint] {
        let res = replace_with_short_answers(factor, FACTOR_ALIAS_PREFIX, 0);
        let blank = ChangeCause::Keystore(KeyError::BlankAnswer);
        assert_eq!(res, Err(ChangeError::NotCommitted(blank)));
    }
}

#[test]
fn partly_written_factor_answers_refuse_replacing_the_only_slot() {
    for written in [8, 16, 31] {
        for factor in [NewFactor::PhonePin, NewFactor::Fingerprint] {
            let res = replace_with_short_answers(factor, FACTOR_ALIAS_PREFIX, written);
            let failed = ChangeCause::EnrollmentFailed;
            assert_eq!(res, Err(ChangeError::NotCommitted(failed)), "{written}");
        }
    }
}

#[test]
fn partly_written_binding_answers_refuse_replacing_the_only_slot() {
    for written in [8, 16, 31] {
        let res = replace_with_short_answers(NewFactor::PhonePin, BIND_ALIAS_PREFIX, written);
        let mismatch = ChangeCause::BindingAnswerMismatch;
        assert_eq!(res, Err(ChangeError::NotCommitted(mismatch)), "{written}");
    }
}

#[test]
fn blank_answers_refuse_a_rekey_and_an_unlock() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let s1 = create_phone(&world, &mut rng);
    let (mut store, _) = open_phone(&world, s1, None);
    let before = disk(&world);
    world.0.borrow_mut().blank_answers = true;
    let res = world.with_env(false, |e| store.rekey(e, &mut rng, Rekey::Monthly));
    let blank = ChangeCause::Keystore(KeyError::BlankAnswer);
    assert_eq!(res, Err(ChangeError::NotCommitted(blank)));
    assert_eq!(disk(&world), before);

    let Ok(Start::Keyring(kr)) = world.with_env(false, |e| start(e, crate::Platform::Phone)) else {
        panic!("expected phone keyring");
    };
    let err = world
        .with_env(false, |e| {
            Store::open(e, &kr, s1, &Inputs::default(), MissingFloor::Refuse)
        })
        .unwrap_err();
    assert_eq!(err, OpenError::FactorKey(KeyError::BlankAnswer));
}
