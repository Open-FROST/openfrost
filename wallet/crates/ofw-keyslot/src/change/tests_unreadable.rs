//! A `keyring` that can't be read before the commit, or in the rollback after a failed rename,
//! refuses the change with `ChangeError::KeyringUnreadable`, deletes nothing and locks the session.
//! A failed read-back after a failed rename, or a failed sync, is `Uncertain`.

use super::tests::open_phone;
use super::tests_stale::{create_phone, disk, pin_slot};
use super::{ChangeError, Rekey};
use crate::entropy::{Draw, Entropy, EntropyError};
use crate::fakes::{FakeWorld, ScriptedEntropy};
use crate::format::Platform;
use crate::store::{Locked, Store};

/// Fails the first draw and makes the next platform call fail once. That call is the rollback
/// guard's read of `keyring`, because the change made nothing yet.
struct FailDrawThenRead<'a> {
    world: &'a FakeWorld,
}

impl Entropy for FailDrawThenRead<'_> {
    fn fill(&mut self, _: Draw, _: &mut [u8]) -> Result<(), EntropyError> {
        let next = self.world.call_count();
        self.world.set_fail_once_at(Some(next));
        Err(EntropyError)
    }
}

type PhoneChange =
    fn(&mut Store, &mut crate::Env<'_>, &mut dyn Entropy, crate::Fresh) -> ChangeError;

fn add(
    store: &mut Store,
    env: &mut crate::Env<'_>,
    rng: &mut dyn Entropy,
    fresh: crate::Fresh,
) -> ChangeError {
    store.add(env, rng, fresh, &pin_slot()).unwrap_err()
}

fn rekey(
    store: &mut Store,
    env: &mut crate::Env<'_>,
    rng: &mut dyn Entropy,
    _: crate::Fresh,
) -> ChangeError {
    store.rekey(env, rng, Rekey::Monthly).unwrap_err()
}

/// Runs `change` on a fresh phone store, with `fail_read` arming the read failure, and checks
/// that it refused as unreadable, locked and left the disk as it was.
fn assert_unreadable_locks(change: PhoneChange, fail_read_at_entry: bool) {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let slot = create_phone(&world, &mut rng);
    let (mut store, fresh) = open_phone(&world, slot, None);
    let before = disk(&world);
    world.clear_calls();

    let err = if fail_read_at_entry {
        world.set_fail_once_at(Some(0));
        world.with_env(false, |e| change(&mut store, e, &mut rng, fresh))
    } else {
        let mut failing = FailDrawThenRead { world: &world };
        world.with_env(false, |e| change(&mut store, e, &mut failing, fresh))
    };
    world.set_fail_once_at(None);

    assert!(matches!(err, ChangeError::KeyringUnreadable(_)), "{err:?}");
    assert!(store.is_locked());
    assert_eq!(store.current_state_key().err(), Some(Locked));
    assert_eq!(disk(&world), before);
}

#[test]
fn an_unreadable_keyring_at_the_rollback_guard_locks_an_add_and_a_rekey() {
    assert_unreadable_locks(add, false);
    assert_unreadable_locks(rekey, false);
}

#[test]
fn an_unreadable_keyring_at_entry_locks_an_add_and_a_rekey() {
    assert_unreadable_locks(add, true);
    assert_unreadable_locks(rekey, true);
}

#[test]
fn an_unreadable_keyring_refuses_create_before_and_after_a_failed_draw() {
    for fail_at_entry in [true, false] {
        let world = FakeWorld::new();
        let mut rng = ScriptedEntropy::new();
        let mut failing = FailDrawThenRead { world: &world };
        let err = if fail_at_entry {
            world.set_fail_once_at(Some(0));
            world.with_env(false, |e| {
                Store::create(e, &mut rng, Platform::Phone, &pin_slot())
            })
        } else {
            world.with_env(false, |e| {
                Store::create(e, &mut failing, Platform::Phone, &pin_slot())
            })
        };
        assert!(
            matches!(err, Err(ChangeError::KeyringUnreadable(_))),
            "{err:?}"
        );
        let inner = world.0.borrow();
        assert!(inner.states.is_empty() && inner.keystore.is_empty());
        assert!(inner.volatile_keyring.is_none() && inner.volatile_temp.is_none());
    }
}

fn count_before(calls: &[&str], k: usize, op: &str) -> usize {
    calls[..k].iter().filter(|c| **c == op).count()
}

#[test]
fn an_unreadable_keyring_at_any_read_of_create_keeps_what_create_made() {
    let rng = ScriptedEntropy::new();
    let probe = FakeWorld::new();
    probe
        .with_env(false, |e| {
            Store::create(e, &mut rng.clone(), Platform::Phone, &pin_slot())
        })
        .expect("probe create");
    let calls = probe.calls();
    let reads: Vec<usize> = (0..calls.len())
        .filter(|&k| calls[k] == "root.read_keyring")
        .collect();
    assert_eq!(
        reads.len(),
        3,
        "at entry, before the state write and before the commit"
    );
    for k in reads {
        let world = FakeWorld::new();
        world.set_fail_once_at(Some(k));
        let err = world.with_env(false, |e| {
            Store::create(e, &mut rng.clone(), Platform::Phone, &pin_slot())
        });
        assert!(
            matches!(err, Err(ChangeError::KeyringUnreadable(_))),
            "{k}: {err:?}"
        );
        for deletion in ["keystore.delete", "root.erase_state", "root.delete_temp"] {
            assert!(!world.calls()[k..].contains(&deletion), "{k} {deletion}");
        }
        let inner = world.0.borrow();
        assert!(
            inner.volatile_keyring.is_none() && inner.volatile_temp.is_none(),
            "{k}"
        );
        let made_keys = count_before(&calls, k, "keystore.create");
        assert_eq!(inner.keystore.len(), made_keys, "{k}");
        assert_eq!(
            inner.states.len(),
            count_before(&calls, k, "states.write"),
            "{k}"
        );
    }
}

#[test]
fn an_unreadable_keyring_after_a_failed_create_rename_deletes_nothing() {
    let rng = ScriptedEntropy::new();
    let probe = FakeWorld::new();
    probe
        .with_env(false, |e| {
            Store::create(e, &mut rng.clone(), Platform::Phone, &pin_slot())
        })
        .expect("probe create");
    let calls = probe.calls();
    let rename = calls
        .iter()
        .position(|c| *c == "root.replace_keyring")
        .expect("rename");

    let world = FakeWorld::new();
    world.set_fail_once_at(Some(rename));
    world.0.borrow_mut().fail_also_at = Some(rename + 2);
    let err = world.with_env(false, |e| {
        Store::create(e, &mut rng.clone(), Platform::Phone, &pin_slot())
    });

    // The read-back after the failed rename finds no keyring, and the guard's read fails.
    assert_eq!(
        world.calls()[rename + 1..rename + 3],
        ["root.read_keyring"; 2]
    );
    assert!(
        matches!(err, Err(ChangeError::KeyringUnreadable(_))),
        "{err:?}"
    );
    for deletion in ["keystore.delete", "root.erase_state", "root.delete_temp"] {
        assert!(!world.calls()[rename..].contains(&deletion), "{deletion}");
    }
    let inner = world.0.borrow();
    assert!(inner.volatile_keyring.is_none() && inner.volatile_temp.is_some());
    assert_eq!(
        inner.keystore.len(),
        count_before(&calls, rename, "keystore.create")
    );
    assert_eq!(inner.states.len(), 1);
}

#[test]
fn an_unreadable_keyring_in_the_rollback_after_a_failed_rename_deletes_nothing() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let slot = create_phone(&world, &mut rng);
    let (mut store, _) = open_phone(&world, slot, None);
    let probe = world.snapshot();
    let (mut copy, _) = open_phone(&probe, slot, None);
    probe.clear_calls();
    probe
        .with_env(false, |e| copy.rekey(e, &mut rng.clone(), Rekey::Monthly))
        .expect("probe rekey");
    let rename = probe
        .calls()
        .iter()
        .position(|c| *c == "root.replace_keyring")
        .expect("rename");
    let old_keyring = world.0.borrow().volatile_keyring.clone();

    world.clear_calls();
    world.set_fail_once_at(Some(rename));
    world.0.borrow_mut().fail_also_at = Some(rename + 2);
    let err = world
        .with_env(false, |e| store.rekey(e, &mut rng.clone(), Rekey::Monthly))
        .unwrap_err();
    world.set_fail_once_at(None);
    world.0.borrow_mut().fail_also_at = None;

    let calls = world.calls();
    // The read-back after the failed rename sees the old keyring, and the guard's read fails.
    assert_eq!(calls[rename + 1..rename + 3], ["root.read_keyring"; 2]);
    assert!(matches!(err, ChangeError::KeyringUnreadable(_)), "{err:?}");
    assert!(store.is_locked());
    for deletion in ["keystore.delete", "root.erase_state", "root.delete_temp"] {
        assert!(!calls[rename..].contains(&deletion), "{deletion}");
    }
    let inner = world.0.borrow();
    assert_eq!(inner.volatile_keyring, old_keyring);
    assert!(
        inner.volatile_temp.is_some(),
        "the staged keyring.tmp stays"
    );
    assert_eq!(inner.states.len(), 2, "the old state and the staged one");
}
