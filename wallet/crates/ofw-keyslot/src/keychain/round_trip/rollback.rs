use super::*;
use crate::DeletionIssue;

fn check_rollback(err: ChangeError, items: &Items, issue: DeletionIssue) {
    let ChangeError::KeychainRollback {
        store,
        slot,
        salt,
        issue: actual,
        cause,
        enclave_pending,
    } = err
    else {
        panic!("missing keychain recovery information: {err}");
    };
    assert!(!enclave_pending);
    assert_eq!(cause, Some(ChangeCause::Keystore(KeyError::Unavailable)));
    assert_eq!(actual, issue);
    let names = keychain_names(store, slot, salt);
    assert_eq!(names, items.deposited.last().unwrap().0);
    assert_eq!(items.deleted, std::slice::from_ref(&names));
    assert!(items.values.contains_key(names.account()));
}

#[test]
fn failed_creation_reports_the_undeleted_item_without_a_keyring() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let mut items = Items {
        fail_read: true,
        fail_delete: true,
        ..Default::default()
    };
    let err = items
        .run(&world, |e| {
            Store::create(e, &mut rng, Platform::Desktop, &ONLY)
        })
        .unwrap_err();
    check_rollback(err, &items, DeletionIssue::Keystore(KeyError::Unavailable));
    assert!(world.0.borrow().durable_keyring.is_none());
    assert!(world.0.borrow().states.is_empty());
}

#[test]
fn failed_add_reports_a_sticky_item_and_keeps_the_live_factor() {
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
    items.fail_read = true;
    items.sticky = true;
    let err = items
        .run(&world, |e| store.add(e, &mut rng, fresh, &ONLY))
        .unwrap_err();
    check_rollback(err, &items, DeletionIssue::AliasStillPresent);
    items.fail_read = false;
    open(&world, &mut items, store.keyring(), &Inputs::default()).unwrap();
    assert_eq!(items.values.len(), 2);
}

#[test]
fn replacement_unwind_rolls_back_only_before_rename() {
    for renamed in [false, true] {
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
        world.0.borrow_mut().panic_after_rename = renamed;
        items.panic_read = !renamed;
        let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            items.run(&world, |e| store.replace(e, &mut rng, fresh, old, &ONLY))
        }));
        assert!(panic.is_err());
        assert!(store.is_locked());
        assert!(items.values.contains_key(items.deposited[0].0.account()));
        assert_eq!(
            items.values.contains_key(items.deposited[1].0.account()),
            renamed
        );
        assert_eq!(world.0.borrow().states.len(), 1 + usize::from(renamed));
        assert_eq!(items.deleted.is_empty(), renamed);
    }
}

fn create_for_floor_test(env: &mut crate::Env<'_>) -> Result<Store, ChangeError> {
    Store::create(env, &mut ScriptedEntropy::new(), Platform::Desktop, &ONLY)
}

fn create_with_failed_floor_rollback(unreadable: bool) -> Option<ChangeCause> {
    let probe = FakeWorld::new();
    let store = Items::default().run(&probe, create_for_floor_test).unwrap();
    let calls = probe.calls();
    let at = calls.iter().rposition(|op| *op == "floor.read").unwrap();
    let world = FakeWorld::new();
    if unreadable {
        world.set_fail_once_at(Some(at));
    } else {
        world.set_swap_at(Some(crate::fakes::WorldSwap {
            at,
            floor: Some((store.store_id(), store.generation())),
            ..Default::default()
        }));
    }
    let mut items = Items {
        fail_delete: true,
        ..Default::default()
    };
    let err = items.run(&world, create_for_floor_test).unwrap_err();
    assert_eq!(err.keychain_names().unwrap(), items.deposited[0].0);
    assert!(world.0.borrow().durable_keyring.is_none());
    let ChangeError::KeychainRollback { cause, issue, .. } = err else {
        panic!("{err:?}")
    };
    assert_eq!(issue, DeletionIssue::Keystore(KeyError::Unavailable));
    cause
}

#[test]
fn failed_floor_rollback_distinguishes_an_existing_record_from_an_io_error() {
    let existing = create_with_failed_floor_rollback(false);
    let unreadable = create_with_failed_floor_rollback(true);
    assert_eq!(existing, Some(ChangeCause::FloorExists));
    assert_eq!(
        unreadable,
        Some(ChangeCause::FloorUnreadable(crate::FloorError::Io))
    );
}
