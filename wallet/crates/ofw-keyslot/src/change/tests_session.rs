//! Single-live-session enforcement per [`crate::Root`].

use super::tests::open_phone;
use super::tests_stale::pin_slot;
use super::{ChangeError, NewFactor, NewSlot, Rekey};
use crate::cleanup::CleanupError;
use crate::fakes::{FakeWorld, ScriptedEntropy};
use crate::format::Platform;
use crate::keys::SlotId;
use crate::open::{Inputs, MissingFloor, OpenError};
use crate::password::Password;
use crate::platform::{state_dir_name, KeyError};
use crate::store::{Locked, Store};

pub(super) fn two_slot_pin_and_pwd(
    pwd: &Password,
) -> (FakeWorld, ScriptedEntropy, SlotId, SlotId, Vec<u8>) {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let mut store = world
        .with_env(false, |e| {
            Store::create(e, &mut rng, Platform::Phone, &pin_slot())
        })
        .expect("create phone store");
    let s1 = store.slot_ids()[0];
    let fresh = world
        .with_env(false, |e| store.reauthenticate(e, s1, &Inputs::default()))
        .expect("reauth s1");
    let f2 = [NewFactor::Password {
        typed: pwd,
        retyped: pwd,
    }];
    let s2 = world
        .with_env(false, |e| {
            store.add(e, &mut rng, fresh, &NewSlot { factors: &f2 })
        })
        .expect("add password slot");
    let old_kr = store.keyring().to_bytes();
    (world, rng, s1, s2, old_kr)
}

pub(super) fn assert_wiped_and_locked(store: &Store, hooks: Vec<ofw_secret::DropHook>) {
    assert!(store.is_locked());
    assert_eq!(store.current_state_key().err(), Some(Locked));
    assert!(!hooks.is_empty());
    for hook in hooks {
        let snap = hook.lock().unwrap().take().expect("secret wiped on lock");
        assert_eq!(snap.len, 0);
        assert!(snap.bytes.iter().all(|&b| b == 0));
    }
}

fn assert_removed_pwd_opens_nothing(
    world: &FakeWorld,
    old_kr: &crate::Keyring,
    b_kr: &crate::Keyring,
    s2: SlotId,
    pwd: &Password,
) {
    let pwd_in = Inputs {
        password: Some(pwd),
    };
    let old_err = world
        .with_env(false, |e| {
            Store::open(e, old_kr, s2, &pwd_in, MissingFloor::Refuse)
        })
        .unwrap_err();
    assert_eq!(old_err, OpenError::BindingKey(KeyError::NotFound));
    let raw_b = b_kr.to_bytes();
    world.0.borrow_mut().volatile_keyring = Some(raw_b.clone());
    world.0.borrow_mut().durable_keyring = Some(raw_b);
    let b_err = world
        .with_env(false, |e| {
            Store::open(e, b_kr, s2, &pwd_in, MissingFloor::Refuse)
        })
        .unwrap_err();
    assert_eq!(b_err, OpenError::SlotNotFound);
}

pub(super) fn restore_keyring(world: &FakeWorld, bytes: &[u8]) {
    let mut inner = world.0.borrow_mut();
    inner.volatile_keyring = Some(bytes.to_vec());
    inner.durable_keyring = Some(bytes.to_vec());
}

#[test]
fn superseded_handle_cannot_resurrect_removed_password_slot() {
    let pwd = Password::from_bytes(b"removed-slot-password").unwrap();
    let (world, mut rng, s1, s2, old_bytes) = two_slot_pin_and_pwd(&pwd);
    let old_kr = crate::Keyring::parse(&old_bytes, Platform::Phone).unwrap();
    let (mut store_a, fresh_a) = open_phone(&world, s1, None);
    let (mut store_b, fresh_b) = open_phone(&world, s1, None);
    world
        .with_env(false, |e| store_b.remove(e, &mut rng, fresh_b, s2, &[s1]))
        .expect("handle B removes password slot");
    let b_kr = store_b.keyring().clone();
    let b_state = state_dir_name(store_b.state_gen());
    let b_key_id = world.0.borrow().states[&b_state].key_id;

    // Put generation g's keyring back so A's matches_disk would pass without session checks.
    restore_keyring(&world, &old_bytes);
    let hooks_a = store_a.record_secret_drops();
    world.clear_calls();
    let req = Rekey::Requested(fresh_a);
    let err = world
        .with_env(false, |e| store_a.rekey(e, &mut rng, req))
        .unwrap_err();
    assert_eq!(err, ChangeError::StaleStore);
    assert!(world.calls().is_empty());
    assert_wiped_and_locked(&store_a, hooks_a);
    assert_eq!(world.0.borrow().states[&b_state].key_id, b_key_id);
    assert_removed_pwd_opens_nothing(&world, &old_kr, &b_kr, s2, &pwd);
    assert_eq!(open_phone(&world, s1, None).0.keyring(), &b_kr);
}

fn open_two_handles() -> (
    FakeWorld,
    ScriptedEntropy,
    SlotId,
    SlotId,
    Store,
    crate::Fresh,
) {
    let pwd = Password::from_bytes(b"reopen-locks-old").unwrap();
    let (world, rng, s1, s2, _) = two_slot_pin_and_pwd(&pwd);
    let (store_a, fresh_a) = open_phone(&world, s1, None);
    let (_store_b, _) = open_phone(&world, s1, None);
    (world, rng, s1, s2, store_a, fresh_a)
}

fn assert_superseded_change_locks(
    run: impl FnOnce(
        &mut Store,
        &mut crate::Env<'_>,
        &mut ScriptedEntropy,
        crate::Fresh,
        SlotId,
        SlotId,
    ) -> Result<(), ChangeError>,
) {
    let (w, mut rng, s1, s2, mut a, fa) = open_two_handles();
    let hooks = a.record_secret_drops();
    w.clear_calls();
    assert_eq!(
        w.with_env(false, |e| run(&mut a, e, &mut rng, fa, s1, s2)),
        Err(ChangeError::StaleStore)
    );
    assert!(w.calls().is_empty());
    assert_wiped_and_locked(&a, hooks);
    assert_eq!(
        w.with_env(false, |e| a.rekey(e, &mut rng, Rekey::Monthly)),
        Err(ChangeError::Locked)
    );
}

#[test]
fn reopened_store_locks_first_handle_on_every_change_with_zero_calls() {
    assert_superseded_change_locks(|a, e, r, _, _, _| a.rekey(e, r, Rekey::Monthly));
    assert_superseded_change_locks(|a, e, r, f, _, _| a.add(e, r, f, &pin_slot()).map(|_| ()));
    assert_superseded_change_locks(|a, e, r, f, s1, s2| a.remove(e, r, f, s2, &[s1]));
    assert_superseded_change_locks(|a, e, r, f, s1, _| {
        a.replace(e, r, f, s1, &pin_slot()).map(|_| ())
    });
}

#[test]
fn reopened_store_locks_first_handle_on_cleanup_and_reauthenticate() {
    let (w, _, s1, _, mut a, _) = open_two_handles();
    let hooks = a.record_secret_drops();
    w.clear_calls();
    assert_eq!(
        w.with_env(false, |e| a.cleanup(e)),
        Err(CleanupError::Locked)
    );
    assert!(w.calls().is_empty());
    assert_wiped_and_locked(&a, hooks);

    let (w, _, _, _, mut a, _) = open_two_handles();
    let hooks = a.record_secret_drops();
    w.clear_calls();
    let err = w
        .with_env(false, |e| a.reauthenticate(e, s1, &Inputs::default()))
        .unwrap_err();
    assert_eq!(err, OpenError::Locked);
    assert!(w.calls().is_empty());
    assert_wiped_and_locked(&a, hooks);
}

fn create_pwd_phone(world: &FakeWorld, rng: &mut ScriptedEntropy, pwd: &Password) -> Store {
    let f1 = [NewFactor::Password {
        typed: pwd,
        retyped: pwd,
    }];
    world
        .with_env(false, |e| {
            Store::create(e, rng, Platform::Phone, &NewSlot { factors: &f1 })
        })
        .expect("create")
}

fn assert_wrong_open_keeps_session(
    world: &FakeWorld,
    store: &Store,
    slot: SlotId,
    wrong: &Password,
) {
    let bad = Inputs {
        password: Some(wrong),
    };
    let kr = store.keyring();
    let err = world
        .with_env(false, |e| {
            Store::open(e, kr, slot, &bad, MissingFloor::Refuse)
        })
        .unwrap_err();
    assert_eq!(err, OpenError::WrapFailed);
    assert_eq!(world.0.borrow().session, store.session_id());
}

#[test]
fn reauthenticate_enrollment_and_failed_open_do_not_begin_new_session() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let pwd = Password::from_bytes(b"session-keep-pw1").unwrap();
    let wrong = Password::from_bytes(b"session-wrong-pw").unwrap();
    let mut store = create_pwd_phone(&world, &mut rng, &pwd);
    let s1 = store.slot_ids()[0];
    let ok = Inputs {
        password: Some(&pwd),
    };
    let fresh = world
        .with_env(false, |e| store.reauthenticate(e, s1, &ok))
        .expect("reauth");
    assert_eq!(world.0.borrow().session, store.session_id());
    world
        .with_env(false, |e| store.add(e, &mut rng, fresh, &pin_slot()))
        .expect("add runs enrollment round trip");
    assert_eq!(world.0.borrow().session, store.session_id());
    assert_wrong_open_keeps_session(&world, &store, s1, &wrong);
    world
        .with_env(false, |e| store.rekey(e, &mut rng, Rekey::Monthly))
        .expect("original handle remains live");
}
