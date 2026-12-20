//! A rollback may itself unwind before the adapter confirms deletion.
use super::*;
use crate::fakes::WorldSwap;
use std::panic::{catch_unwind, AssertUnwindSafe};

fn assert_panic<T>(outcome: std::thread::Result<T>, message: &str) {
    let Err(payload) = outcome else {
        panic!("expected unwind")
    };
    let actual = payload
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| payload.downcast_ref::<String>().map(String::as_str));
    assert_eq!(actual, Some(message));
}

fn interrupted_replace(
    expected: &str,
    inject: impl FnOnce(&FakeWorld, &mut Store, &mut Items),
) -> (FakeWorld, Items) {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let mut items = Items::default();
    let mut store = items
        .run(&world, |e| {
            Store::create(e, &mut rng, Platform::Desktop, &ONLY)
        })
        .unwrap();
    let old = store.slot_ids()[0];
    let fresh = items
        .run(&world, |e| store.reauthenticate(e, old, &Inputs::default()))
        .unwrap();
    world.clear_calls();
    world.0.borrow_mut().panic_sync_root = true;
    inject(&world, &mut store, &mut items);
    let result = catch_unwind(AssertUnwindSafe(|| {
        items.run(&world, |e| store.replace(e, &mut rng, fresh, old, &ONLY))
    }));
    assert_panic(result, expected);
    assert!(store.is_locked());
    assert_eq!(items.deposited.len(), 2);
    assert!(items.values.contains_key(items.deposited[0].0.account()));
    (world, items)
}

fn assert_only_new_deleted(world: &FakeWorld, items: &Items) {
    let new = &items.deposited[1].0;
    assert_eq!(items.deleted, std::slice::from_ref(new));
    assert!(!items.values.contains_key(new.account()));
    let calls = world.calls();
    assert!(calls.ends_with(&["root.sync_root", "floor.read", "root.read_keyring"]));
    // Staging first clears leftovers. Count only erasures after the new state write.
    let start = calls.iter().position(|op| *op == "states.write").unwrap();
    let count = |name| calls[start..].iter().filter(|v| **v == name).count();
    assert_eq!(count("root.erase_state"), 1);
    assert_eq!(count("root.sync_root"), 1);
    assert_eq!(count("root.delete_temp"), count("root.write_temp"));
}

#[test]
fn rollback_sync_panic_rechecks_the_owner_and_deletes_only_the_new_item() {
    let (world, items) = interrupted_replace("sync_root unwound", |_, _, i| i.fail_read = true);
    assert_only_new_deleted(&world, &items);
}

#[test]
fn nested_rollback_panic_preserves_the_staging_panic() {
    let (world, items) = interrupted_replace("read unwound", |_, _, i| i.panic_read = true);
    assert_only_new_deleted(&world, &items);
}

#[test]
fn a_changed_owner_blocks_the_native_retry() {
    let (probe, _) = interrupted_replace("sync_root unwound", |_, _, i| i.fail_read = true);
    let at = probe
        .calls()
        .iter()
        .position(|op| *op == "root.sync_root")
        .unwrap();
    for floor in [false, true] {
        let (world, items) = interrupted_replace("sync_root unwound", |w, s, i| {
            i.fail_read = true;
            w.set_swap_at(Some(WorldSwap {
                at,
                keyring: (!floor).then_some(None),
                floor: floor.then_some((s.store_id(), s.generation() + 1)),
                ..Default::default()
            }));
        });
        assert!(items.deleted.is_empty());
        assert_eq!(items.values.len(), 2);
        assert_eq!(world.calls()[at + 1..].first(), Some(&"floor.read"));
    }
}

#[test]
fn a_post_rename_sync_panic_never_deletes_an_item() {
    let (world, items) = interrupted_replace("sync_root unwound", |_, _, _| {});
    assert!(world
        .calls()
        .ends_with(&["root.replace_keyring", "root.sync_root"]));
    assert!(items.deleted.is_empty());
    assert_eq!(items.values.len(), 2);
}

#[test]
fn a_proven_failed_rename_allows_native_recovery() {
    let (probe, _) = interrupted_replace("sync_root unwound", |_, _, _| {});
    let at = probe
        .calls()
        .iter()
        .position(|op| *op == "root.replace_keyring")
        .unwrap();
    let (world, items) =
        interrupted_replace("sync_root unwound", |w, _, _| w.set_fail_once_at(Some(at)));
    assert_only_new_deleted(&world, &items);
}

#[test]
fn a_delete_panic_keeps_the_confirmed_deposit_pending() {
    let world = FakeWorld::new();
    let mut items = Items {
        fail_read: true,
        panic_delete_once: true,
        ..Default::default()
    };
    let result = catch_unwind(AssertUnwindSafe(|| {
        items.run(&world, |env| {
            Store::create(env, &mut ScriptedEntropy::new(), Platform::Desktop, &ONLY)
        })
    }));
    assert_panic(result, "delete unwound");
    assert!(world
        .calls()
        .ends_with(&["root.sync_root", "root.read_keyring"]));
    assert_eq!(
        items.deleted,
        [items.deposited[0].0.clone(), items.deposited[0].0.clone()]
    );
    assert!(items.values.is_empty());
}

#[test]
fn an_unreadable_owner_blocks_the_native_retry() {
    let (probe, _) = interrupted_replace("sync_root unwound", |_, _, i| i.fail_read = true);
    let sync = probe
        .calls()
        .iter()
        .position(|op| *op == "root.sync_root")
        .unwrap();
    for at in [sync + 1, sync + 2] {
        let (world, items) = interrupted_replace("sync_root unwound", |w, _, i| {
            i.fail_read = true;
            w.set_fail_once_at(Some(at));
        });
        assert!(items.deleted.is_empty());
        assert_eq!(items.values.len(), 2);
        assert_eq!(world.call_count(), at + 1);
    }
}

#[test]
fn a_panicking_native_retry_cannot_replace_the_first_panic() {
    let (_, items) = interrupted_replace("read unwound", |_, _, i| {
        i.panic_read = true;
        i.panic_delete_once = true;
    });
    assert_eq!(items.deleted, [items.deposited[1].0.clone()]);
    assert_eq!(items.values.len(), 2);
}

struct BadDrop;

impl Drop for BadDrop {
    fn drop(&mut self) {
        panic!("secondary panic payload dropped");
    }
}

#[test]
fn a_panicking_payload_cannot_preempt_the_native_retry() {
    let (world, items) = interrupted_replace("read unwound", |w, _, i| {
        w.0.borrow_mut().panic_sync_root = false;
        i.panic_read = true;
        i.before_delete = Some(Box::new(|| std::panic::panic_any(BadDrop)));
    });
    let new = &items.deposited[1].0;
    assert_eq!(items.deleted, [new.clone(), new.clone()]);
    assert!(!items.values.contains_key(new.account()));
    assert!(world
        .calls()
        .ends_with(&["floor.read", "root.read_keyring"]));
}

#[test]
fn a_panicking_retry_payload_cannot_replace_the_first_panic() {
    let (_, items) = interrupted_replace("read unwound", |_, _, i| {
        i.panic_read = true;
        i.before_delete = Some(Box::new(|| std::panic::panic_any(BadDrop)));
    });
    assert_eq!(items.deleted, [items.deposited[1].0.clone()]);
    assert_eq!(items.values.len(), 2);
}

#[test]
fn recovery_sees_wiped_secrets_and_stops_on_a_returned_error() {
    use std::{cell::Cell, rc::Rc};
    let wiped = Rc::new(Cell::new(false));
    let observed = wiped.clone();
    let (_, items) = interrupted_replace("read unwound", |w, s, i| {
        w.0.borrow_mut().panic_sync_root = false;
        let hooks = s.record_secret_drops();
        i.panic_read = true;
        i.fail_delete = true;
        i.before_delete = Some(Box::new(move || {
            observed.set(hooks.iter().all(|hook| {
                let snap = hook.lock().unwrap();
                snap.as_ref()
                    .is_some_and(|drop| drop.len == 0 && drop.bytes.iter().all(|&b| b == 0))
            }));
        }));
    });
    assert_eq!(items.deleted, [items.deposited[1].0.clone()]);
    assert_eq!(items.values.len(), 2);
    assert!(wiped.get());
}

struct ThrowsOnDrop<T: Send + 'static>(Option<T>);

impl<T: Send + 'static> Drop for ThrowsOnDrop<T> {
    fn drop(&mut self) {
        std::panic::panic_any(self.0.take().unwrap());
    }
}

#[test]
fn recovery_drops_the_payload_of_a_panicking_destructor() {
    use std::sync::Arc;
    for during_retry in [false, true] {
        let witness = Arc::new(());
        let payload = ThrowsOnDrop(Some(witness.clone()));
        let (_, items) = interrupted_replace("read unwound", |w, _, i| {
            w.0.borrow_mut().panic_sync_root = during_retry;
            i.panic_read = true;
            i.before_delete = Some(Box::new(move || std::panic::panic_any(payload)));
        });
        assert_eq!(Arc::strong_count(&witness), 1);
        assert_eq!(items.values.len(), if during_retry { 2 } else { 1 });
    }
}

#[test]
fn a_second_panicking_destructor_cannot_replace_the_original_panic() {
    struct Again;
    impl Drop for Again {
        fn drop(&mut self) {
            panic!("another destructor panicked");
        }
    }
    let (_, items) = interrupted_replace("read unwound", |_, _, i| {
        i.panic_read = true;
        i.before_delete = Some(Box::new(|| {
            std::panic::panic_any(ThrowsOnDrop(Some(Again)))
        }));
    });
    assert_eq!(items.values.len(), 2);
}
