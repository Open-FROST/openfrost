//! Settlement, start and create-over-pending tests for K1.

use std::panic::{catch_unwind, AssertUnwindSafe};

use crate::fakes::{FakeWorld, ScriptedEntropy};
use crate::hardware::fake::{Devices, TOUCH};
use crate::*;

pub(super) fn pwd(bytes: &[u8]) -> Password {
    Password::from_bytes(bytes).unwrap()
}

pub(super) fn create_desktop_touch_and_pwd(
    dev: &mut Devices,
    world: &FakeWorld,
    rng: &mut ScriptedEntropy,
    p: &Password,
) -> (Store, SlotId, SlotId) {
    let f1 = [
        TOUCH,
        NewFactor::Password {
            typed: p,
            retyped: p,
        },
    ];
    let s = NewSlot { factors: &f1 };
    let mut store = dev
        .run(world, |e| Store::create(e, rng, Platform::Desktop, &s))
        .unwrap();
    let slot_a = store.slot_ids()[0];
    let inputs = Inputs { password: Some(p) };
    let fresh = dev.run(world, |e| store.reauthenticate(e, slot_a, &inputs));
    let f2 = [NewFactor::Password {
        typed: p,
        retyped: p,
    }];
    let s2 = NewSlot { factors: &f2 };
    let slot_b = dev.run(world, |e| store.add(e, rng, fresh.unwrap(), &s2));
    (store, slot_a, slot_b.unwrap())
}

pub(super) fn open_started(
    dev: &mut Devices,
    world: &FakeWorld,
    platform: Platform,
    slot: Option<SlotId>,
    p: Option<&Password>,
) -> Store {
    let Start::Keyring(kr) = dev.run(world, |e| start(e, platform)).unwrap() else {
        panic!("expected keyring");
    };
    let id = slot.unwrap_or_else(|| kr.slots()[0].id);
    let inputs = Inputs { password: p };
    dev.run(world, |e| {
        Store::open(e, &kr, id, &inputs, MissingFloor::Refuse)
    })
    .unwrap()
    .0
}

pub(super) fn single_created_bytes(
    platform: Platform,
    store: StoreId,
    origin: PendingOrigin,
    tag: &str,
) -> Vec<u8> {
    PendingRecord::new(
        platform,
        store,
        origin,
        vec![PendingEntry::created(tag.into())],
    )
    .unwrap()
    .to_bytes()
}

fn create_desktop_touch(
    dev: &mut Devices,
    world: &FakeWorld,
    rng: &mut ScriptedEntropy,
) -> (Store, String) {
    let slot = NewSlot { factors: &[TOUCH] };
    let store = dev
        .run(world, |e| Store::create(e, rng, Platform::Desktop, &slot))
        .unwrap();
    let tag = dev.chip.keys.keys().next().unwrap().clone();
    (store, tag)
}

#[cfg(feature = "mac-signer")]
fn create_mac_password(
    dev: &mut Devices,
    world: &FakeWorld,
    rng: &mut ScriptedEntropy,
    p: &Password,
) -> Store {
    let factors = [NewFactor::Password {
        typed: p,
        retyped: p,
    }];
    let slot = NewSlot { factors: &factors };
    dev.run(world, |e| Store::create(e, rng, Platform::MacSigner, &slot))
        .unwrap()
}

#[cfg(feature = "mac-signer")]
#[test]
fn open_retires_a_binding_key_whose_deletion_was_interrupted() {
    let (mut dev, world, mut rng) = (Devices::default(), FakeWorld::new(), ScriptedEntropy::new());
    let p = pwd(b"mac-bind-password");
    let mut store = create_mac_password(&mut dev, &world, &mut rng, &p);
    let old_tag = format!("org.openfrost.signer.bind.{}", store.binding_id().to_hex());
    dev.chip.sticky = true;
    let err = dev
        .run(&world, |e| store.rekey(e, &mut rng, Rekey::Monthly))
        .unwrap_err();
    assert_eq!(err, ChangeError::Cleanup(CleanupIssue::AliasStillPresent));
    dev.chip.sticky = false;
    let reopened = open_started(&mut dev, &world, Platform::MacSigner, None, Some(&p));
    assert!(!dev.chip.keys.contains_key(&old_tag) && dev.chip.keys.len() == 1);
    assert_eq!(reopened.cleanup_issue(), None);
    assert!(world.0.borrow().durable_pending.is_none());
}

#[test]
fn open_retires_a_removed_touch_id_key_after_a_crash_before_step_seven() {
    let (mut dev, world, mut rng) = (Devices::default(), FakeWorld::new(), ScriptedEntropy::new());
    let p = pwd(b"desktop-fallback1");
    let (mut store, slot_a, slot_b) = create_desktop_touch_and_pwd(&mut dev, &world, &mut rng, &p);
    let inputs = Inputs { password: Some(&p) };
    let fresh = dev
        .run(&world, |e| store.reauthenticate(e, slot_b, &inputs))
        .unwrap();
    world.0.borrow_mut().panic_adopt = true;
    let _ = catch_unwind(AssertUnwindSafe(|| {
        dev.run(&world, |e| {
            store.remove(e, &mut rng, fresh, slot_a, &[slot_b])
        })
    }));
    world.0.borrow_mut().panic_adopt = false;
    assert_eq!(dev.chip.keys.len(), 1);
    let reopened = open_started(&mut dev, &world, Platform::Desktop, Some(slot_b), Some(&p));
    assert!(dev.chip.keys.is_empty());
    assert_eq!(reopened.cleanup_issue(), None);
    assert!(world.0.borrow().durable_pending.is_none());
}

#[test]
fn start_without_a_keyring_never_deletes_an_enclave_key() {
    let (mut dev, world, mut rng) = (Devices::default(), FakeWorld::new(), ScriptedEntropy::new());
    let (store, tag) = create_desktop_touch(&mut dev, &world, &mut rng);
    world.0.borrow_mut().volatile_keyring = None;
    let id = store.store_id();
    let cases = [
        (
            single_created_bytes(Platform::Desktop, id, PendingOrigin::Create, &tag),
            PendingRecordState::Create { entries: 1 },
        ),
        (
            single_created_bytes(Platform::Desktop, id, PendingOrigin::Change, &tag),
            PendingRecordState::Change { entries: 1 },
        ),
        (b"corrupt".to_vec(), PendingRecordState::Invalid),
    ];
    for (raw, want) in cases {
        world.0.borrow_mut().volatile_pending = Some(raw.clone());
        let err = dev
            .run(&world, |e| start(e, Platform::Desktop))
            .unwrap_err();
        assert_eq!(err, StartError::PendingRecord(want));
        assert!(dev.chip.keys.contains_key(&tag));
        assert_eq!(world.0.borrow().volatile_pending, Some(raw));
    }
}

fn lose_keyring(world: &FakeWorld, record: &[u8]) -> Option<Vec<u8>> {
    let mut w = world.0.borrow_mut();
    (w.volatile_pending, w.durable_pending) = (Some(record.to_vec()), Some(record.to_vec()));
    w.durable_keyring = None;
    w.volatile_keyring.take()
}

/// The record of a create can still name live keys: the keyring may have committed and then moved.
#[test]
fn create_refuses_a_record_from_an_earlier_create_until_the_erase() {
    let (mut dev, world, mut rng) = (Devices::default(), FakeWorld::new(), ScriptedEntropy::new());
    let (store, old_tag) = create_desktop_touch(&mut dev, &world, &mut rng);
    let id = store.store_id();
    let raw = single_created_bytes(Platform::Desktop, id, PendingOrigin::Create, &old_tag);
    let keyring = lose_keyring(&world, &raw);
    let slot = NewSlot { factors: &[TOUCH] };
    let mut create = |dev: &mut Devices, world: &FakeWorld| {
        dev.run(world, |e| {
            Store::create(e, &mut rng, Platform::Desktop, &slot)
        })
    };
    let refused = ChangeError::PendingRecord(PendingRecordIssue::FromCreate);
    assert_eq!(create(&mut dev, &world).unwrap_err(), refused);
    assert!(dev.chip.keys.contains_key(&old_tag) && dev.chip.delete_calls.is_empty());
    assert_eq!(world.0.borrow().volatile_pending, Some(raw));

    let restored = world.snapshot();
    restored.0.borrow_mut().volatile_keyring = keyring;
    open_started(&mut dev, &restored, Platform::Desktop, None, None);
    assert!(dev.chip.keys.contains_key(&old_tag));

    dev.run(&world, |e| erase_enclave_keys(e, Platform::Desktop))
        .unwrap();
    assert!(dev.chip.keys.contains_key(&old_tag) && dev.chip.delete_calls.is_empty());
    create(&mut dev, &world).unwrap();
    assert!(dev.chip.keys.contains_key(&old_tag) && dev.chip.keys.len() == 2);
    assert!(world.0.borrow().durable_pending.is_none());
}

#[test]
fn create_refuses_a_record_from_a_change() {
    let (mut dev, world, mut rng) = (Devices::default(), FakeWorld::new(), ScriptedEntropy::new());
    let (store, tag) = create_desktop_touch(&mut dev, &world, &mut rng);
    let change = single_created_bytes(
        Platform::Desktop,
        store.store_id(),
        PendingOrigin::Change,
        &tag,
    );
    world.0.borrow_mut().volatile_keyring = None;
    let slot = NewSlot { factors: &[TOUCH] };
    for (bytes, want) in [
        (change, PendingRecordIssue::FromChange),
        (b"invalid".to_vec(), PendingRecordIssue::Invalid),
    ] {
        world.0.borrow_mut().volatile_pending = Some(bytes);
        let err = dev
            .run(&world, |e| {
                Store::create(e, &mut rng, Platform::Desktop, &slot)
            })
            .unwrap_err();
        assert_eq!(err, ChangeError::PendingRecord(want));
        assert!(dev.chip.keys.contains_key(&tag));
    }
}

#[cfg(feature = "mac-signer")]
fn check_restored_after_rekey(post_rename: bool) {
    let (mut dev, world, mut rng) = (Devices::default(), FakeWorld::new(), ScriptedEntropy::new());
    let p = pwd(b"mac-restore-pwd1");
    let mut store = create_mac_password(&mut dev, &world, &mut rng, &p);
    world.0.borrow_mut().fail_sync_root = post_rename;
    world.0.borrow_mut().fail_floor_read = (!post_rename).then_some(FloorError::Io);
    let _ = dev.run(&world, |e| store.rekey(e, &mut rng, Rekey::Monthly));
    world.0.borrow_mut().fail_sync_root = false;
    world.0.borrow_mut().fail_floor_read = None;
    let saved = world.0.borrow_mut().volatile_keyring.take();
    let res = dev.run(&world, |e| start(e, Platform::MacSigner));
    if post_rename {
        let ok = matches!(
            res,
            Err(StartError::PendingRecord(PendingRecordState::Change { .. }))
        );
        assert!(ok);
    }
    world.0.borrow_mut().volatile_keyring = saved;
    let opened = open_started(&mut dev, &world, Platform::MacSigner, None, Some(&p));
    assert!(opened.cleanup_issue().is_none() && dev.chip.keys.len() == 1);
}

#[cfg(feature = "mac-signer")]
#[test]
fn a_keyring_restored_after_an_interrupted_rekey_still_opens() {
    check_restored_after_rekey(false);
    check_restored_after_rekey(true);
}
