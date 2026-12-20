use super::*;
use crate::{CleanupIssue, Rekey, Salt, SlotId};

fn create(world: &FakeWorld, items: &mut Items, rng: &mut ScriptedEntropy) -> Store {
    items
        .run(world, |e| Store::create(e, rng, Platform::Desktop, &ONLY))
        .unwrap()
}

#[test]
fn opening_another_root_keeps_a_pending_enrollment() {
    let world = FakeWorld::new();
    let mut items = Items::default();
    let mut rng = ScriptedEntropy::new();
    let store = create(&world, &mut items, &mut rng);
    let copy = world.snapshot();
    let (entry, secret) = crate::enroll_keychain(&mut rng).unwrap();
    let slot = SlotId::new([0xab; crate::keys::ID_LEN]);
    let pending = keychain_names(store.store_id(), slot, entry.salt);
    crate::Keychain::deposit(&mut items, &pending, &entry, &secret).unwrap();
    drop(secret);
    let (mut root, _, mut states, _) = copy.handles();
    let (_, _, _, mut floor) = world.handles();
    let mut env = crate::Env {
        root: &mut root,
        states: &mut states,
        keystore: &mut crate::DesktopKeystore(&mut items),
        floor: Some(&mut floor),
    };
    let kr = store.keyring();
    let inputs = Inputs::default();
    let first = kr.slots()[0].id;
    Store::open(&mut env, kr, first, &inputs, MissingFloor::Refuse).unwrap();
    assert!(items.deleted.is_empty());
    assert!(items.values.contains_key(pending.account()));
}

#[test]
fn rekey_and_replacement_preserve_every_other_account_even_with_the_same_slot_id() {
    let world = FakeWorld::new();
    let mut items = Items::default();
    let mut rng = ScriptedEntropy::new();
    let mut store = create(&world, &mut items, &mut rng);
    let old = store.slot_ids()[0];
    let other = keychain_names(store.store_id(), old, Salt::new([0; crate::keys::SALT_LEN]));
    items
        .values
        .insert(other.account().into(), Secret::zeroed(KEY_LEN));
    items.run(&world, |env| {
        let fresh = store.reauthenticate(env, old, &Inputs::default()).unwrap();
        store.rekey(env, &mut rng, Rekey::Requested(fresh)).unwrap();
        let fresh = store.reauthenticate(env, old, &Inputs::default()).unwrap();
        store.replace(env, &mut rng, fresh, old, &ONLY).unwrap();
    });
    assert_eq!(items.deleted, std::slice::from_ref(&items.deposited[0].0));
    assert!(items.values.contains_key(other.account()));
}

#[test]
fn step_seven_checks_the_removed_item_and_locks_on_failure() {
    let world = FakeWorld::new();
    let mut items = Items::default();
    let mut rng = ScriptedEntropy::new();
    let mut store = create(&world, &mut items, &mut rng);
    let old = store.slot_ids()[0];
    items.sticky = true;
    let err = items
        .run(&world, |env| {
            let fresh = store.reauthenticate(env, old, &Inputs::default()).unwrap();
            store.replace(env, &mut rng, fresh, old, &ONLY)
        })
        .unwrap_err();
    assert_retirement_reported(err, &items, CleanupIssue::AliasStillPresent);
    assert!(store.is_locked());
    assert_eq!(items.values.len(), 2);
    assert_eq!(
        world.0.borrow().floor[&store.store_id()],
        store.generation()
    );
}

#[test]
fn keychain_replace_deletes_only_the_previous_factor_and_renews_the_secret() {
    let _checks = watch_drops();
    let world = FakeWorld::new();
    let mut items = Items::default();
    let mut rng = ScriptedEntropy::new();
    rng.queue(Draw::KeychainSecret, MATERIAL.to_vec());
    let mut store = items
        .run(&world, |env| {
            Store::create(env, &mut rng, Platform::Desktop, &ONLY)
        })
        .unwrap();
    let old = store.slot_ids()[0];
    let new = items
        .run(&world, |env| {
            let fresh = store.reauthenticate(env, old, &Inputs::default()).unwrap();
            store.replace(env, &mut rng, fresh, old, &ONLY)
        })
        .unwrap();
    assert_ne!(old, new);
    assert_eq!(items.deleted, std::slice::from_ref(&items.deposited[0].0));
    assert_eq!(items.values.len(), 1);
    assert!(items.values[items.deposited[1].0.account()].as_bytes() != MATERIAL);
    let reopened = open(&world, &mut items, store.keyring(), &Inputs::default()).unwrap();
    assert!(bool::from(store.master_key().ct_eq(reopened.master_key())));
    assert_wiped(6);
}

#[test]
fn keychain_add_keeps_both_items_until_remove_commits() {
    let _checks = watch_drops();
    let world = FakeWorld::new();
    let mut items = Items::default();
    let mut rng = ScriptedEntropy::new();
    items.run(&world, |env| {
        let mut store = Store::create(env, &mut rng, Platform::Desktop, &ONLY).unwrap();
        let first = store.slot_ids()[0];
        let fresh = store
            .reauthenticate(env, first, &Inputs::default())
            .unwrap();
        let second = store.add(env, &mut rng, fresh, &ONLY).unwrap();
        let fresh = store
            .reauthenticate(env, second, &Inputs::default())
            .unwrap();
        store
            .remove(env, &mut rng, fresh, first, &[second])
            .unwrap();
        store
            .reauthenticate(env, second, &Inputs::default())
            .unwrap();
    });
    assert_eq!(items.deposited.len(), 2);
    assert_eq!(items.deleted, std::slice::from_ref(&items.deposited[0].0));
    assert_eq!(items.values.len(), 1);
    assert!(items.values.contains_key(items.deposited[1].0.account()));
    assert_wiped(7);
}

fn password_factor(pwd: &Password) -> [NewFactor<'_>; 1] {
    [NewFactor::Password {
        typed: pwd,
        retyped: pwd,
    }]
}

fn password_and_native_slots(
    world: &FakeWorld,
    items: &mut Items,
    pwd: &Password,
) -> (Keyring, SlotId, SlotId) {
    let mut rng = ScriptedEntropy::new();
    let mut store = create(world, items, &mut rng);
    let native = store.slot_ids()[0];
    let factors = password_factor(pwd);
    let password = items.run(world, |env| {
        let fresh = store
            .reauthenticate(env, native, &Inputs::default())
            .unwrap();
        store
            .add(env, &mut rng, fresh, &NewSlot { factors: &factors })
            .unwrap()
    });
    (store.keyring().clone(), native, password)
}

fn without_adapter<T>(world: &FakeWorld, f: impl FnOnce(&mut crate::Env<'_>) -> T) -> T {
    let (mut root, _, mut states, mut floor) = world.handles();
    f(&mut crate::Env {
        root: &mut root,
        states: &mut states,
        keystore: &mut crate::NoKeystore,
        floor: Some(&mut floor),
    })
}

fn missing_retirement_adapter(replace: bool) {
    let world = FakeWorld::new();
    let mut items = Items::default();
    let pwd = Password::from_bytes(b"keep password slot").unwrap();
    let (kr, native, password) = password_and_native_slots(&world, &mut items, &pwd);
    let inputs = Inputs {
        password: Some(&pwd),
    };
    let mut rng = ScriptedEntropy::new();
    without_adapter(&world, |env| {
        let (mut store, fresh) =
            Store::open(env, &kr, password, &inputs, MissingFloor::Refuse).unwrap();
        let factors = password_factor(&pwd);
        let spec = NewSlot { factors: &factors };
        let result = if replace {
            store
                .replace(env, &mut rng, fresh, native, &spec)
                .map(|_| ())
        } else {
            store.remove(env, &mut rng, fresh, native, &[password])
        };
        let cause = ChangeCause::Keystore(KeyError::Unavailable);
        assert_eq!(result, Err(ChangeError::NotCommitted(cause)));
        assert!(!store.is_locked());
    });
    assert!(rng.log().is_empty());
    assert_eq!(world.0.borrow().durable_keyring, Some(kr.to_bytes()));
    assert_eq!(items.values.len(), 1);
}

#[test]
fn removal_requires_the_native_adapter_before_staging() {
    missing_retirement_adapter(false);
}

#[test]
fn replacement_requires_the_native_adapter_before_staging() {
    missing_retirement_adapter(true);
}

fn replace_with_fault(
    fault: impl FnOnce(&FakeWorld, &Store),
) -> (FakeWorld, Items, Store, Result<SlotId, ChangeError>) {
    let world = FakeWorld::new();
    let mut items = Items::default();
    let mut rng = ScriptedEntropy::new();
    let mut store = create(&world, &mut items, &mut rng);
    let old = store.slot_ids()[0];
    let result = items.run(&world, |env| {
        let fresh = store.reauthenticate(env, old, &Inputs::default()).unwrap();
        world.clear_calls();
        fault(&world, &store);
        store.replace(env, &mut rng, fresh, old, &ONLY)
    });
    (world, items, store, result)
}

fn replacement_call(name: &str) -> usize {
    let (world, _, _, result) = replace_with_fault(|_, _| {});
    result.unwrap();
    world.calls().iter().position(|op| *op == name).unwrap()
}

#[test]
fn failed_state_listing_still_retires_only_the_removed_item() {
    let at = replacement_call("root.states");
    let (world, items, store, result) =
        replace_with_fault(|world, _| world.set_fail_once_at(Some(at)));
    assert!(matches!(
        result,
        Err(ChangeError::Cleanup(CleanupIssue::Io(_)))
    ));
    assert!(store.is_locked());
    assert_eq!(
        world.0.borrow().floor[&store.store_id()],
        store.generation()
    );
    assert_eq!(items.deleted, std::slice::from_ref(&items.deposited[0].0));
    assert_eq!(items.values.len(), 1);
    assert!(items.values.contains_key(items.deposited[1].0.account()));
}

#[test]
fn failed_state_listing_rechecks_ownership_before_retiring_an_item() {
    let at = replacement_call("root.states");
    let (world, items, store, result) = replace_with_fault(|world, store| {
        world.set_fail_once_at(Some(at));
        world.set_swap_at(Some(crate::fakes::WorldSwap {
            at,
            floor: Some((store.store_id(), u64::MAX)),
            ..Default::default()
        }));
    });
    assert_retirement_reported(result.unwrap_err(), &items, CleanupIssue::BelowFloor);
    assert!(store.is_locked());
    assert!(!world.calls().contains(&"floor.raise"));
    assert!(items.deleted.is_empty());
    assert_eq!(items.values.len(), 2);
}

fn assert_retirement_reported(err: ChangeError, items: &Items, issue: CleanupIssue) {
    let ChangeError::KeychainPending { cause, .. } = err else {
        panic!("missing retired keychain identity in {err:?}");
    };
    assert_eq!(cause, KeychainPendingCause::Cleanup(issue));
    assert_eq!(err.keychain_names().unwrap(), items.deposited[0].0);
}

#[test]
fn failed_adoption_reports_the_old_item() {
    let at = replacement_call("states.adopt");
    let (_, items, store, result) = replace_with_fault(|w, _| w.set_fail_once_at(Some(at)));
    let err = result.unwrap_err();
    let ChangeError::KeychainPending { cause, .. } = err else {
        panic!("{err:?}")
    };
    assert_eq!(cause, KeychainPendingCause::Damaged(crate::StateError::Io));
    assert_eq!(err.keychain_names().unwrap(), items.deposited[0].0);
    assert!(items.deleted.is_empty() && store.is_locked());
}
