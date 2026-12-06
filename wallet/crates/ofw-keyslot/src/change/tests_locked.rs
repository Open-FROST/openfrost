//! Store locking after Uncertain, Damaged and floor-raise failures.

use super::tests::open_phone;
use super::tests_stale::{create_phone, pin_slot};
use super::{ChangeError, CleanupIssue, NewFactor, NewSlot, Rekey};
use crate::cleanup::CleanupError;
use crate::fakes::{FakeWorld, ScriptedEntropy};
use crate::format::Platform;
use crate::keys::SlotId;
use crate::open::{Inputs, MissingFloor};
use crate::password::Password;
use crate::platform::FloorError;
use crate::store::{start, Fresh, Locked, Start, Store};

fn assert_hooks_wiped(hooks: Vec<ofw_secret::DropHook>) {
    assert!(!hooks.is_empty());
    for hook in hooks {
        let snap = hook
            .lock()
            .unwrap()
            .take()
            .expect("secret must wipe when store locks");
        assert_eq!(snap.len, 0);
        assert!(snap.bytes.iter().all(|&b| b == 0));
    }
}

fn assert_locked_refuses_everything(
    store: &mut Store,
    world: &FakeWorld,
    with_floor: bool,
    slot: SlotId,
    new_slot: &NewSlot<'_>,
) {
    let mut rng = ScriptedEntropy::new();
    let (sid, gen_num) = (store.store_id(), store.generation());
    assert!(store.is_locked());
    assert_eq!(store.current_state_key().err(), Some(Locked));
    let f = || Fresh::new(sid, gen_num);
    let c = world.with_env(with_floor, |e| store.cleanup(e));
    let a = world.with_env(with_floor, |e| store.add(e, &mut rng, f(), new_slot));
    let rm = world.with_env(with_floor, |e| {
        store.remove(e, &mut rng, f(), slot, &[slot])
    });
    let rp = world.with_env(with_floor, |e| {
        store.replace(e, &mut rng, f(), slot, new_slot)
    });
    let rk = world.with_env(with_floor, |e| store.rekey(e, &mut rng, Rekey::Monthly));
    assert_eq!(c, Err(CleanupError::Locked));
    assert_eq!(a, Err(ChangeError::Locked));
    assert_eq!(rm, Err(ChangeError::Locked));
    assert_eq!(rp, Err(ChangeError::Locked));
    assert_eq!(rk, Err(ChangeError::Locked));
}

fn rekey_call_at(world: &FakeWorld, slot: SlotId, rng: &ScriptedEntropy, op: &str) -> usize {
    let probe = world.snapshot();
    let mut store = open_phone(&probe, slot, None).0;
    probe.clear_calls();
    probe
        .with_env(false, |env| {
            store.rekey(env, &mut rng.clone(), Rekey::Monthly)
        })
        .expect("probe rekey");
    probe
        .calls()
        .iter()
        .position(|c| *c == op)
        .expect("call present")
}

fn create_desktop(world: &FakeWorld, rng: &mut ScriptedEntropy, pwd: &Password) -> (Store, SlotId) {
    let spec = NewSlot {
        factors: &[NewFactor::Password {
            typed: pwd,
            retyped: pwd,
        }],
    };
    let store = world
        .with_env(true, |env| {
            Store::create(env, rng, Platform::Desktop, &spec)
        })
        .expect("create desktop");
    let slot = store.slot_ids()[0];
    (store, slot)
}

fn open_desktop(world: &FakeWorld, slot: SlotId, pwd: &Password) -> (Store, Fresh) {
    let Start::Keyring(kr) = world
        .with_env(true, |env| start(env, Platform::Desktop))
        .unwrap()
    else {
        panic!("desktop keyring");
    };
    let inputs = Inputs {
        password: Some(pwd),
    };
    world
        .with_env(true, |env| {
            Store::open(env, &kr, slot, &inputs, MissingFloor::Refuse)
        })
        .expect("open desktop")
}

#[test]
fn uncertain_commit_locks_store_and_wipes_secrets() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let slot = create_phone(&world, &mut rng);
    let (mut store, _) = open_phone(&world, slot, None);
    let hooks = store.record_secret_drops();
    let at = rekey_call_at(&world, slot, &rng, "root.sync_root");

    world.clear_calls();
    world.set_fail_once_at(Some(at));
    let err = world
        .with_env(false, |env| store.rekey(env, &mut rng, Rekey::Monthly))
        .unwrap_err();
    world.set_fail_once_at(None);

    assert!(matches!(err, ChangeError::Uncertain(_)));
    assert_hooks_wiped(hooks);
    assert_locked_refuses_everything(&mut store, &world, false, slot, &pin_slot());
}

#[test]
fn damaged_adopt_locks_store_and_wipes_secrets() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let slot = create_phone(&world, &mut rng);
    let (mut store, _) = open_phone(&world, slot, None);
    let hooks = store.record_secret_drops();
    let at = rekey_call_at(&world, slot, &rng, "states.adopt");

    world.clear_calls();
    world.set_fail_once_at(Some(at));
    let err = world
        .with_env(false, |env| store.rekey(env, &mut rng, Rekey::Monthly))
        .unwrap_err();
    world.set_fail_once_at(None);

    assert!(matches!(err, ChangeError::Damaged(_)));
    assert_hooks_wiped(hooks);
    assert_locked_refuses_everything(&mut store, &world, false, slot, &pin_slot());
}

#[test]
fn step_seven_floor_raise_failure_locks_store_on_add() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let pwd = Password::from_bytes(b"lock-floor-add77").unwrap();
    let spec = NewSlot {
        factors: &[NewFactor::Password {
            typed: &pwd,
            retyped: &pwd,
        }],
    };
    let (_created, slot) = create_desktop(&world, &mut rng, &pwd);
    let (mut store, fresh) = open_desktop(&world, slot, &pwd);
    world.set_fail_floor_raise(Some(FloorError::Unavailable));
    let err = world
        .with_env(true, |env| store.add(env, &mut rng, fresh, &spec))
        .unwrap_err();
    world.set_fail_floor_raise(None);
    assert_eq!(
        err,
        ChangeError::Cleanup(CleanupIssue::Floor(FloorError::Unavailable))
    );
    assert_locked_refuses_everything(&mut store, &world, true, slot, &spec);
}

#[test]
fn step_seven_floor_raise_failure_locks_store_on_rekey() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let pwd = Password::from_bytes(b"lock-floor-rek77").unwrap();
    let spec = NewSlot {
        factors: &[NewFactor::Password {
            typed: &pwd,
            retyped: &pwd,
        }],
    };
    let (mut store, slot) = create_desktop(&world, &mut rng, &pwd);
    world.set_fail_floor_raise(Some(FloorError::Io));
    let err = world
        .with_env(true, |env| store.rekey(env, &mut rng, Rekey::Monthly))
        .unwrap_err();
    world.set_fail_floor_raise(None);
    assert_eq!(
        err,
        ChangeError::Cleanup(CleanupIssue::Floor(FloorError::Io))
    );
    assert_locked_refuses_everything(&mut store, &world, true, slot, &spec);
}

#[test]
fn cleanup_floor_raise_failure_locks_store_and_wipes_secrets() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let pwd = Password::from_bytes(b"lock-floor-clean").unwrap();
    let spec = NewSlot {
        factors: &[NewFactor::Password {
            typed: &pwd,
            retyped: &pwd,
        }],
    };
    let (mut store, slot) = create_desktop(&world, &mut rng, &pwd);
    let hooks = store.record_secret_drops();
    world.set_fail_floor_raise(Some(FloorError::Unavailable));

    let err = world.with_env(true, |env| store.cleanup(env)).unwrap_err();
    world.set_fail_floor_raise(None);

    assert_eq!(err, CleanupError::Floor(FloorError::Unavailable));
    assert_hooks_wiped(hooks);
    assert_locked_refuses_everything(&mut store, &world, true, slot, &spec);
}

fn step_seven_call_at(world: &FakeWorld, slot: SlotId, rng: &ScriptedEntropy, op: &str) -> usize {
    let probe = world.snapshot();
    let mut store = open_phone(&probe, slot, None).0;
    probe.clear_calls();
    probe
        .with_env(false, |env| {
            store.rekey(env, &mut rng.clone(), Rekey::Monthly)
        })
        .expect("probe rekey");
    probe
        .calls()
        .iter()
        .rposition(|c| *c == op)
        .expect("step 7 call present")
}

fn assert_step_seven_rekey_locks(
    setup_fault: impl FnOnce(&FakeWorld, &Store, SlotId, &ScriptedEntropy),
    clear_fault: impl FnOnce(&FakeWorld),
    want: impl FnOnce(CleanupIssue) -> bool,
) {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let slot = create_phone(&world, &mut rng);
    let (mut store, _) = open_phone(&world, slot, None);
    setup_fault(&world, &store, slot, &rng);
    let err = world
        .with_env(false, |env| store.rekey(env, &mut rng, Rekey::Monthly))
        .unwrap_err();
    clear_fault(&world);
    let ChangeError::Cleanup(issue) = err else {
        panic!("expected step 7 Cleanup error, got {err:?}");
    };
    assert!(want(issue), "unexpected cleanup issue: {issue:?}");
    assert_locked_refuses_everything(&mut store, &world, false, slot, &pin_slot());
    let (reopened, _) = open_phone(&world, slot, None);
    assert_eq!(reopened.generation(), 2);
    assert_eq!(reopened.cleanup_issue(), None);
    assert_eq!(world.0.borrow().states.len(), 1);
}

#[test]
fn step_seven_io_and_keystore_failures_lock_store_and_next_open_cleans() {
    assert_step_seven_rekey_locks(
        |w, _, slot, rng| {
            let at = step_seven_call_at(w, slot, rng, "root.erase_state");
            w.clear_calls();
            w.set_fail_once_at(Some(at));
        },
        |w| w.set_fail_once_at(None),
        |issue| matches!(issue, CleanupIssue::Io(_)),
    );
    assert_step_seven_rekey_locks(
        |w, _, _, _| w.0.borrow_mut().fail_delete_alias = true,
        |w| w.0.borrow_mut().fail_delete_alias = false,
        |issue| matches!(issue, CleanupIssue::Keystore(_)),
    );
}

#[test]
fn step_seven_still_present_failures_lock_store_and_next_open_cleans() {
    assert_step_seven_rekey_locks(
        |w, s, _, _| {
            let old = crate::platform::state_dir_name(s.state_gen());
            w.0.borrow_mut().sticky_states.insert(old);
        },
        |w| w.0.borrow_mut().sticky_states.clear(),
        |issue| issue == CleanupIssue::StateStillPresent,
    );
    assert_step_seven_rekey_locks(
        |w, s, _, _| {
            let old = crate::platform::binding_alias(s.binding_id());
            w.0.borrow_mut().sticky_aliases.insert(old);
        },
        |w| w.0.borrow_mut().sticky_aliases.clear(),
        |issue| issue == CleanupIssue::AliasStillPresent,
    );
}
