use super::*;
use crate::{CleanupError, KeychainNames, Salt, SlotId, StoreId};

fn obsolete(kr: &Keyring) -> KeychainNames {
    keychain_names(
        kr.header().store_id,
        SlotId::new([0xab; crate::keys::ID_LEN]),
        Salt::new([0xcd; crate::keys::SALT_LEN]),
    )
}

fn insert(items: &mut Items, account: &str) {
    items.values.insert(account.into(), Secret::zeroed(KEY_LEN));
}

#[test]
fn keychain_cleanup_keeps_every_live_slot_and_ignores_unrelated_names() {
    let _checks = watch_drops();
    let (world, mut items, kr) = setup();
    let old = obsolete(&kr);
    unrelated_accounts(&mut items, &kr, &old);
    let keep = items.values.len();
    insert(&mut items, old.account());
    let store = open(&world, &mut items, &kr, &Inputs::default()).unwrap();
    assert_eq!(store.cleanup_issue(), None);
    assert_eq!(items.deleted, [old]);
    assert_eq!(items.values.len(), keep);
}

fn unrelated_accounts(items: &mut Items, kr: &Keyring, old: &KeychainNames) {
    let store = kr.header().store_id;
    let live = keychain_names(
        store,
        kr.slots()[0].id,
        Salt::new([0; crate::keys::SALT_LEN]),
    );
    let other = old.account().replace(
        &store.to_hex(),
        &StoreId::new([0; crate::keys::ID_LEN]).to_hex(),
    );
    for account in [
        live.account().to_owned(),
        other,
        old.account().replace("ab", "AB"),
        old.account().replace("cd", "CC"),
        format!("{}x", old.account()),
        old.account().replace("ks.", "pwslot."),
        format!("floor.{}", store.to_hex()),
        "staging.directory".into(),
    ] {
        insert(items, &account);
    }
}

#[test]
fn keychain_cleanup_confirms_deletion_and_retries_next_open() {
    let _checks = watch_drops();
    let (world, mut items, kr) = setup();
    let old = obsolete(&kr);
    insert(&mut items, old.account());
    items.sticky = true;
    let store = open(&world, &mut items, &kr, &Inputs::default()).unwrap();
    assert_eq!(store.cleanup_issue(), Some(CleanupError::AliasStillPresent));
    items.sticky = false;
    let store = open(&world, &mut items, &kr, &Inputs::default()).unwrap();
    assert_eq!(store.cleanup_issue(), None);
    assert_eq!(items.deleted, [old.clone(), old]);
    assert_eq!(items.values.len(), 1);
}

#[test]
fn keychain_cleanup_rechecks_floor_after_listing_before_deleting() {
    let _checks = watch_drops();
    let (world, mut items, kr) = setup();
    insert(&mut items, obsolete(&kr).account());
    items.raise_on_list = Some(world.clone());
    let err = open(&world, &mut items, &kr, &Inputs::default()).unwrap_err();
    assert_eq!(err, OpenError::Cleanup(CleanupError::BelowFloor));
    assert!(items.deleted.is_empty());
    assert_eq!(items.values.len(), 2);
}

#[test]
fn keychain_cleanup_rejects_an_oversized_listing() {
    let _checks = watch_drops();
    let (world, mut items, kr) = setup();
    insert(&mut items, obsolete(&kr).account());
    for i in 0..4096 {
        insert(&mut items, &format!("unrelated.{i}"));
    }
    let store = open(&world, &mut items, &kr, &Inputs::default()).unwrap();
    assert_eq!(
        store.cleanup_issue(),
        Some(CleanupError::Keystore(KeyError::Unavailable))
    );
    assert!(items.deleted.is_empty());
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
