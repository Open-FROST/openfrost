//! Never-delete invariants for `enclave-pending` settlement (K1 test group 8).

use super::tests_settle::{create_desktop_touch_and_pwd, pwd, single_created_bytes};
use crate::fakes::{FakeWorld, ScriptedEntropy};
use crate::hardware::fake::Devices;
use crate::*;

fn assert_entry_dropped_without_touching(
    dev: &mut Devices,
    world: &FakeWorld,
    kr: &Keyring,
    slot: SlotId,
    p: &Password,
    tag: &str,
    entry: PendingEntry,
) {
    let rec = PendingRecord::new(
        kr.header().platform,
        kr.header().store_id,
        PendingOrigin::Change,
        vec![entry],
    )
    .unwrap();
    world.0.borrow_mut().volatile_pending = Some(rec.to_bytes());
    let inputs = Inputs { password: Some(p) };
    let (opened, _) = dev
        .run(world, |e| {
            Store::open(e, kr, slot, &inputs, MissingFloor::Refuse)
        })
        .unwrap();
    assert_eq!(opened.cleanup_issue(), None);
    assert!(dev.chip.keys.contains_key(tag));
    assert!(dev.chip.delete_calls.is_empty());
    assert!(world.0.borrow().volatile_pending.is_none());
}

#[test]
fn never_deletes_live_key_with_restored_older_keyring_and_newer_record() {
    let (mut dev, world, mut rng) = (Devices::default(), FakeWorld::new(), ScriptedEntropy::new());
    let p = pwd(b"older-keyring-pwd");
    let (mut store, slot_a, slot_b) = create_desktop_touch_and_pwd(&mut dev, &world, &mut rng, &p);
    let older_kr = store.keyring().clone();
    let live_tag = dev.chip.keys.keys().next().unwrap().clone();
    let inputs = Inputs { password: Some(&p) };
    let fresh = dev
        .run(&world, |e| store.reauthenticate(e, slot_b, &inputs))
        .unwrap();
    world.0.borrow_mut().fail_sync_root = true;
    let _ = dev.run(&world, |e| {
        store.remove(e, &mut rng, fresh, slot_a, &[slot_b])
    });
    world.0.borrow_mut().fail_sync_root = false;
    world.0.borrow_mut().volatile_keyring = Some(older_kr.to_bytes());
    let (opened, _) = dev
        .run(&world, |e| {
            Store::open(e, &older_kr, slot_a, &inputs, MissingFloor::Refuse)
        })
        .unwrap();
    assert!(dev.chip.keys.contains_key(&live_tag) && dev.chip.delete_calls.is_empty());
    assert_eq!(opened.cleanup_issue(), None);
    assert!(world.0.borrow().durable_pending.is_none());
}

#[test]
fn never_deletes_live_key_with_newer_keyring_and_older_record() {
    let (mut dev, world, mut rng) = (Devices::default(), FakeWorld::new(), ScriptedEntropy::new());
    let p = pwd(b"newer-keyring-pwd");
    let (store, slot_a, _) = create_desktop_touch_and_pwd(&mut dev, &world, &mut rng, &p);
    let live_tag = dev.chip.keys.keys().next().unwrap().clone();
    let raw = single_created_bytes(
        Platform::Desktop,
        store.store_id(),
        PendingOrigin::Create,
        &live_tag,
    );
    world.0.borrow_mut().volatile_pending = Some(raw);
    let (kr, inputs) = (store.keyring().clone(), Inputs { password: Some(&p) });
    let (opened, _) = dev
        .run(&world, |e| {
            Store::open(e, &kr, slot_a, &inputs, MissingFloor::Refuse)
        })
        .unwrap();
    assert!(dev.chip.keys.contains_key(&live_tag) && dev.chip.delete_calls.is_empty());
    assert_eq!(opened.cleanup_issue(), None);
    assert!(world.0.borrow().volatile_pending.is_none());
}

#[test]
fn never_deletes_live_key_with_foreign_store_record_refused_whole() {
    let (mut dev, world, mut rng) = (Devices::default(), FakeWorld::new(), ScriptedEntropy::new());
    let p = pwd(b"foreign-store-pwd");
    let (store, slot_a, _) = create_desktop_touch_and_pwd(&mut dev, &world, &mut rng, &p);
    let other = StoreId::new([0xfe; 16]);
    let foreign = format!(
        "org.openfrost.wallet.ks.{}.{}.{}",
        other.to_hex(),
        "11".repeat(16),
        "22".repeat(8)
    );
    dev.chip.create(&foreign, EnclaveRole::TouchId).unwrap();
    let rec = single_created_bytes(Platform::Desktop, other, PendingOrigin::Change, &foreign);
    world.0.borrow_mut().volatile_pending = Some(rec.clone());
    let (kr, inputs) = (store.keyring().clone(), Inputs { password: Some(&p) });
    let (opened, _) = dev
        .run(&world, |e| {
            Store::open(e, &kr, slot_a, &inputs, MissingFloor::Refuse)
        })
        .unwrap();
    assert_eq!(opened.cleanup_issue(), Some(CleanupError::PendingRecord));
    assert!(dev.chip.keys.contains_key(&foreign) && dev.chip.delete_calls.is_empty());
    assert_eq!(world.0.borrow().volatile_pending, Some(rec));
}

#[test]
fn never_deletes_live_touch_id_key_named_as_created_or_retiring() {
    let (mut dev, world, mut rng) = (Devices::default(), FakeWorld::new(), ScriptedEntropy::new());
    let p = pwd(b"tampered-touch-id");
    let (store, slot_a, _) = create_desktop_touch_and_pwd(&mut dev, &world, &mut rng, &p);
    let tag = dev.chip.keys.keys().next().unwrap().clone();
    let pk = dev.chip.public_key(&tag).unwrap();
    let kr = store.keyring().clone();
    assert_entry_dropped_without_touching(
        &mut dev,
        &world,
        &kr,
        slot_a,
        &p,
        &tag,
        PendingEntry::created(tag.clone()),
    );
    assert_entry_dropped_without_touching(
        &mut dev,
        &world,
        &kr,
        slot_a,
        &p,
        &tag,
        PendingEntry::retiring(tag.clone(), pk),
    );
}

#[cfg(feature = "mac-signer")]
#[test]
fn never_deletes_live_binding_key_named_as_created_or_retiring() {
    let (mut dev, world, mut rng) = (Devices::default(), FakeWorld::new(), ScriptedEntropy::new());
    let p = pwd(b"tampered-bind-key");
    let f = [NewFactor::Password {
        typed: &p,
        retyped: &p,
    }];
    let s = NewSlot { factors: &f };
    let store = dev
        .run(&world, |e| {
            Store::create(e, &mut rng, Platform::MacSigner, &s)
        })
        .unwrap();
    let tag = format!("org.openfrost.signer.bind.{}", store.binding_id().to_hex());
    let pk = dev.chip.public_key(&tag).unwrap();
    let (kr, slot) = (store.keyring().clone(), store.slot_ids()[0]);
    for entry in [
        PendingEntry::created(tag.clone()),
        PendingEntry::retiring(tag.clone(), pk),
    ] {
        assert_entry_dropped_without_touching(&mut dev, &world, &kr, slot, &p, &tag, entry);
    }
}

#[cfg(feature = "mac-signer")]
fn verify_uncertain_rekey_resolution(power_loss: bool) {
    let (mut dev, world, mut rng) = (Devices::default(), FakeWorld::new(), ScriptedEntropy::new());
    let slot = NewSlot {
        factors: &[NewFactor::TouchId],
    };
    let mut store = dev
        .run(&world, |e| {
            Store::create(e, &mut rng, Platform::MacSigner, &slot)
        })
        .unwrap();
    let old_bind = format!("org.openfrost.signer.bind.{}", store.binding_id().to_hex());
    world.0.borrow_mut().fail_sync_root = true;
    let err = dev
        .run(&world, |e| store.rekey(e, &mut rng, Rekey::Monthly))
        .unwrap_err();
    assert!(matches!(err, ChangeError::Uncertain(_)));
    world.0.borrow_mut().fail_sync_root = false;
    if power_loss {
        world.power_loss();
    } else {
        world.restart_without_power_loss();
    }
    let opened =
        super::tests_settle::open_started(&mut dev, &world, Platform::MacSigner, None, None);
    let live_bind = format!("org.openfrost.signer.bind.{}", opened.binding_id().to_hex());
    assert_eq!(opened.cleanup_issue(), None);
    assert_eq!(live_bind == old_bind, power_loss);
    assert!(dev.chip.keys.contains_key(&live_bind) && dev.chip.keys.len() == 2);
    assert!(world.0.borrow().durable_pending.is_none());
}

#[cfg(feature = "mac-signer")]
#[test]
fn never_deletes_live_key_after_uncertain_rename_resolved_either_way() {
    verify_uncertain_rekey_resolution(false);
    verify_uncertain_rekey_resolution(true);
}
