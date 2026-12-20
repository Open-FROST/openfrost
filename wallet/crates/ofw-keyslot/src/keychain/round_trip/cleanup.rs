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
    assert_eq!(err, ChangeError::Cleanup(CleanupIssue::AliasStillPresent));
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
