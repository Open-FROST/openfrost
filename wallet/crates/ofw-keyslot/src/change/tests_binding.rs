//! Binding-key double-query verification and call-order checks for phone changes.

use super::tests::{open_phone, reauth_phone};
use super::tests_stale::{create_phone, disk, pin_slot};
use super::{ChangeCause, ChangeError, NewFactor, NewSlot, Rekey};
use crate::fakes::{FakeWorld, ScriptedEntropy};
use crate::keys::SlotId;
use crate::platform::{KeyError, BIND_ALIAS_PREFIX};
use crate::store::Store;

fn two_slot_store() -> (FakeWorld, ScriptedEntropy, Store, SlotId, SlotId) {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let s1 = create_phone(&world, &mut rng);
    let (mut store, fresh) = open_phone(&world, s1, None);
    let fp = NewSlot {
        factors: &[NewFactor::Fingerprint],
    };
    let s2 = world
        .with_env(false, |e| store.add(e, &mut rng, fresh, &fp))
        .expect("add second slot");
    (world, rng, store, s1, s2)
}

fn binding_answer_indices(world: &FakeWorld) -> Vec<usize> {
    world
        .answer_calls()
        .into_iter()
        .filter(|(_, alias)| alias.starts_with(BIND_ALIAS_PREFIX))
        .map(|(idx, _)| idx)
        .collect()
}

fn assert_flip_rolls_back(
    world: &FakeWorld,
    s1: SlotId,
    s2: SlotId,
    at: usize,
    run: impl FnOnce(&FakeWorld, &mut Store, &mut ScriptedEntropy, crate::Fresh) -> ChangeError,
) {
    let snap = world.snapshot();
    let (mut store, fresh) = open_phone(&snap, s1, None);
    let before = disk(&snap);
    snap.clear_calls();
    snap.set_flip_answer_at(Some(at));
    let err = run(&snap, &mut store, &mut ScriptedEntropy::new(), fresh);
    snap.set_flip_answer_at(None);
    assert_eq!(
        err,
        ChangeError::NotCommitted(ChangeCause::BindingAnswerMismatch)
    );
    assert_eq!(disk(&snap), before);
    assert_eq!(open_phone(&snap, s1, None).0.generation(), 2);
    assert_eq!(open_phone(&snap, s2, None).0.generation(), 2);
}

#[test]
fn flipped_binding_answer_during_rekey_rolls_back_and_keeps_old_store() {
    let (world, _, _, s1, s2) = two_slot_store();
    let probe = world.snapshot();
    let mut ps = open_phone(&probe, s1, None).0;
    probe.clear_calls();
    probe
        .with_env(false, |e| {
            ps.rekey(e, &mut ScriptedEntropy::new(), Rekey::Monthly)
        })
        .expect("probe rekey");
    let bind_calls = binding_answer_indices(&probe);
    assert!(!bind_calls.is_empty());
    for at in bind_calls {
        assert_flip_rolls_back(&world, s1, s2, at, |w, st, rng, _| {
            w.with_env(false, |e| st.rekey(e, rng, Rekey::Monthly))
                .unwrap_err()
        });
    }
}

#[test]
fn flipped_binding_answer_during_remove_rolls_back_and_keeps_old_store() {
    let (world, _, _, s1, s2) = two_slot_store();
    let probe = world.snapshot();
    let (mut ps, pf) = open_phone(&probe, s1, None);
    probe.clear_calls();
    probe
        .with_env(false, |e| {
            ps.remove(e, &mut ScriptedEntropy::new(), pf, s2, &[s1])
        })
        .expect("probe remove");
    let bind_calls = binding_answer_indices(&probe);
    assert!(!bind_calls.is_empty());
    for at in bind_calls {
        assert_flip_rolls_back(&world, s1, s2, at, |w, st, rng, f| {
            w.with_env(false, |e| st.remove(e, rng, f, s2, &[s1]))
                .unwrap_err()
        });
    }
}

#[test]
fn flipped_binding_answer_during_add_rolls_back_and_keeps_old_store() {
    let (world, _, _, s1, s2) = two_slot_store();
    let probe = world.snapshot();
    let (mut ps, pf) = open_phone(&probe, s1, None);
    probe.clear_calls();
    probe
        .with_env(false, |e| {
            ps.add(e, &mut ScriptedEntropy::new(), pf, &pin_slot())
        })
        .expect("probe add");
    // Exclude the final binding call inside enrollment's round-trip verification.
    let mut bind_calls = binding_answer_indices(&probe);
    bind_calls.pop().expect("verify_enrollment binding call");
    assert!(!bind_calls.is_empty());
    for at in bind_calls {
        assert_flip_rolls_back(&world, s1, s2, at, |w, st, rng, f| {
            w.with_env(false, |e| st.add(e, rng, f, &pin_slot()))
                .unwrap_err()
        });
    }
}

fn probe_last_factor_answer(
    world: &FakeWorld,
    rng: &ScriptedEntropy,
    s1: SlotId,
    fp: &NewSlot<'_>,
) -> usize {
    let probe = world.snapshot();
    let (mut ps, pf) = open_phone(&probe, s1, None);
    probe.clear_calls();
    probe
        .with_env(false, |e| ps.add(e, &mut rng.clone(), pf, fp))
        .expect("probe add");
    probe
        .answer_calls()
        .into_iter()
        .filter(|(_, alias)| alias.starts_with(crate::platform::FACTOR_ALIAS_PREFIX))
        .map(|(idx, _)| idx)
        .next_back()
        .expect("second factor answer call")
}

#[test]
fn enrollment_mismatch_on_second_hardware_answer_rolls_back() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let s1 = create_phone(&world, &mut rng);
    let (mut store, fresh) = open_phone(&world, s1, None);
    let fp = NewSlot {
        factors: &[NewFactor::Fingerprint],
    };
    let at = probe_last_factor_answer(&world, &rng, s1, &fp);
    let before = disk(&world);
    world.clear_calls();
    world.set_flip_answer_at(Some(at));
    let err = world
        .with_env(false, |env| store.add(env, &mut rng, fresh, &fp))
        .unwrap_err();
    world.set_flip_answer_at(None);
    assert_eq!(
        err,
        ChangeError::NotCommitted(ChangeCause::EnrollmentFailed)
    );
    assert_eq!(disk(&world), before);
    assert!(world.0.borrow().volatile_temp.is_none());
}

fn call_index(world: &FakeWorld, op: &str) -> usize {
    world
        .calls()
        .iter()
        .position(|c| *c == op)
        .expect("call present")
}

#[test]
fn rekey_and_remove_collect_remaining_binding_answers_before_states_write() {
    let (world, mut rng, mut store, s1, s2) = two_slot_store();

    world.clear_calls();
    world
        .with_env(false, |e| store.rekey(e, &mut rng, Rekey::Monthly))
        .expect("rekey");
    let bind_create = call_index(&world, "keystore.create");
    let write_idx = call_index(&world, "states.write");
    let rekey_binds = binding_answer_indices(&world);
    assert_eq!(rekey_binds.len(), 4);
    assert!(rekey_binds
        .iter()
        .all(|&idx| bind_create < idx && idx < write_idx));

    let fresh = reauth_phone(&world, &mut store, s1, None);
    world.clear_calls();
    world
        .with_env(false, |e| store.remove(e, &mut rng, fresh, s2, &[s1]))
        .expect("remove");
    let bind_create = call_index(&world, "keystore.create");
    let write_idx = call_index(&world, "states.write");
    let rem_binds = binding_answer_indices(&world);
    assert_eq!(rem_binds.len(), 2);
    assert!(rem_binds
        .iter()
        .all(|&idx| bind_create < idx && idx < write_idx));
}

#[test]
fn replace_collects_remaining_binding_answers_before_states_write() {
    let (world, mut rng, mut store, s1, s2) = two_slot_store();
    let fresh = reauth_phone(&world, &mut store, s1, None);
    world.clear_calls();
    world
        .with_env(false, |e| {
            store.replace(e, &mut rng, fresh, s2, &pin_slot())
        })
        .expect("replace");
    let bind_create = call_index(&world, "keystore.create");
    let write_idx = call_index(&world, "states.write");
    let binds = binding_answer_indices(&world);
    assert_eq!(binds.len(), 5);
    assert!(binds[..2]
        .iter()
        .all(|&idx| bind_create < idx && idx < write_idx));
    assert!(binds[2..].iter().all(|&idx| idx > write_idx));
}

#[test]
fn noop_binding_answer_refuses_change_as_blank() {
    let (world, mut rng, mut store, s1, _) = two_slot_store();
    let before = disk(&world);
    world.0.borrow_mut().noop_binding_answer = true;
    let res = world.with_env(false, |e| store.rekey(e, &mut rng, Rekey::Monthly));
    world.0.borrow_mut().noop_binding_answer = false;

    assert_eq!(
        res,
        Err(ChangeError::NotCommitted(ChangeCause::Keystore(
            KeyError::BlankAnswer
        )))
    );
    assert_eq!(disk(&world), before);
    assert_eq!(open_phone(&world, s1, None).0.generation(), 2);
}
