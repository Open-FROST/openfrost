use super::*;
use crate::fakes::WorldSwap;

pub(super) fn assert_deposit_reported(err: ChangeError, items: &Items) -> KeychainPendingCause {
    let ChangeError::KeychainPending { cause, salt, .. } = err else {
        panic!("missing keychain identity in {err:?}")
    };
    let names = err.keychain_names().unwrap();
    let (expected, entry) = items.deposited.last().unwrap();
    assert_eq!(&names, expected);
    assert_eq!(salt, entry.salt);
    assert!(items.values.contains_key(names.account()));
    assert!(items.deleted.is_empty());
    assert!(err.to_string().contains(&cause.to_string()));
    cause
}

fn add_with_fault(
    fault: impl FnOnce(&FakeWorld, &mut Items, &Store),
) -> (FakeWorld, Items, Result<crate::SlotId, ChangeError>) {
    let world = FakeWorld::new();
    let mut items = Items::default();
    let mut rng = ScriptedEntropy::new();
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
    fault(&world, &mut items, &store);
    let result = items.run(&world, |e| store.add(e, &mut rng, fresh, &ONLY));
    assert_eq!(store.is_locked(), result.is_err());
    (world, items, result)
}

#[test]
fn pending_add_reports_the_new_item_after_a_floor_refusal() {
    let (probe, _, added) = add_with_fault(|_, _, _| {});
    added.unwrap();
    let at = probe
        .calls()
        .iter()
        .rposition(|op| *op == "floor.read")
        .unwrap();
    for rollback in [false, true] {
        let (_, items, result) = add_with_fault(|world, items, store| {
            items.fail_read = rollback;
            world.set_swap_at(Some(WorldSwap {
                at,
                floor: Some((store.store_id(), store.generation() + 1)),
                ..Default::default()
            }));
        });
        assert_eq!(items.values.len(), 2);
        let cause = assert_deposit_reported(result.unwrap_err(), &items);
        assert_eq!(cause, KeychainPendingCause::BelowFloor);
    }
}

#[test]
fn pending_add_reports_the_new_item_after_a_disk_refusal() {
    let (probe, _, added) = add_with_fault(|_, _, _| {});
    added.unwrap();
    let at = probe
        .calls()
        .iter()
        .rposition(|op| *op == "root.read_keyring")
        .unwrap();
    for unreadable in [false, true] {
        let (_, items, result) = add_with_fault(|world, _, _| {
            if unreadable {
                world.set_fail_once_at(Some(at));
            } else {
                world.set_swap_keyring_at(Some((at, None)));
            }
        });
        assert_eq!(items.values.len(), 2);
        let cause = assert_deposit_reported(result.unwrap_err(), &items);
        if unreadable {
            assert!(matches!(cause, KeychainPendingCause::KeyringUnreadable(_)));
        } else {
            assert_eq!(cause, KeychainPendingCause::StaleStore);
        }
    }
}

#[test]
fn pending_add_reports_the_new_item_after_an_uncertain_sync() {
    let (_, items, result) =
        add_with_fault(|world, _, _| world.0.borrow_mut().fail_sync_root = true);
    assert_eq!(items.values.len(), 2);
    let cause = assert_deposit_reported(result.unwrap_err(), &items);
    assert!(matches!(cause, KeychainPendingCause::Uncertain(err) if err.op() == "sync_root"));
}

#[test]
fn pending_create_reports_the_new_item_if_a_keyring_appears() {
    let world = FakeWorld::new();
    let mut items = Items::default();
    let create = |env: &mut crate::Env<'_>| {
        Store::create(env, &mut ScriptedEntropy::new(), Platform::Desktop, &ONLY)
    };
    items.run(&world, create).unwrap();
    let at = world
        .calls()
        .iter()
        .rposition(|op| *op == "root.read_keyring")
        .unwrap();
    let world = FakeWorld::new();
    world.set_swap_keyring_at(Some((at, Some(vec![]))));
    let mut items = Items::default();
    let err = items.run(&world, create).unwrap_err();
    assert_eq!(
        assert_deposit_reported(err, &items),
        KeychainPendingCause::StoreExists
    );
}

#[test]
fn pending_add_reports_a_failed_rollback_floor_read() {
    let (probe, _, added) = add_with_fault(|_, _, _| {});
    added.unwrap();
    let at = probe
        .calls()
        .iter()
        .rposition(|op| *op == "floor.read")
        .unwrap();
    let (_, items, result) = add_with_fault(|world, items, _| {
        items.fail_read = true;
        world.set_fail_once_at(Some(at));
    });
    let cause = assert_deposit_reported(result.unwrap_err(), &items);
    assert_eq!(
        cause,
        KeychainPendingCause::FloorUnreadable(crate::FloorError::Io)
    );
}

#[test]
fn pending_add_reports_an_uncertain_rename_when_readback_fails() {
    let (probe, _, added) = add_with_fault(|_, _, _| {});
    added.unwrap();
    let rename = probe
        .calls()
        .iter()
        .position(|op| *op == "root.replace_keyring")
        .unwrap();
    let (world, items, result) = add_with_fault(|world, _, _| {
        world.set_fail_once_at(Some(rename));
        world.0.borrow_mut().fail_also_at = Some(rename + 1);
    });
    assert_eq!(world.calls()[rename + 1], "root.read_keyring");
    let cause = assert_deposit_reported(result.unwrap_err(), &items);
    assert!(matches!(cause, KeychainPendingCause::Uncertain(err) if err.op() == "replace_keyring"));
}
