//! K2 rollback, panic isolation and combined Keychain + Enclave failure tests.

use std::panic::{catch_unwind, AssertUnwindSafe};

use super::tests_settle::{create_desktop_touch_and_pwd, pwd};
use crate::fakes::{FakeWorld, ScriptedEntropy};
use crate::hardware::fake::{Devices, SECURITY, TOUCH};
use crate::keychain::fake::Items;
use crate::*;

fn run_with_both<T>(
    world: &FakeWorld,
    dev: &mut Devices,
    items: &mut Items,
    f: impl FnOnce(&mut Env<'_>) -> T,
) -> T {
    let (mut root, _, mut states, mut floor) = world.handles();
    let mut base = DesktopKeystore(items);
    let mut keys = HardwareKeystore {
        base: &mut base,
        enclave: Some(&mut dev.chip),
        security_key: Some(&mut dev.fido),
    };
    f(&mut Env {
        root: &mut root,
        keystore: &mut keys,
        states: &mut states,
        floor: Some(&mut floor),
    })
}

fn desktop_pwd_store(
    dev: &mut Devices,
    world: &FakeWorld,
    rng: &mut ScriptedEntropy,
    p: &Password,
) -> Store {
    let f = [NewFactor::Password {
        typed: p,
        retyped: p,
    }];
    dev.run(world, |e| {
        Store::create(e, rng, Platform::Desktop, &NewSlot { factors: &f })
    })
    .unwrap()
}

#[test]
fn failed_rollback_keeps_every_unverified_key_in_the_record() {
    let (mut dev, world, mut rng) = (Devices::default(), FakeWorld::new(), ScriptedEntropy::new());
    let p = pwd(b"desktop-base-pwd1");
    let mut store = desktop_pwd_store(&mut dev, &world, &mut rng, &p);
    let (base_slot, inputs) = (store.slot_ids()[0], Inputs { password: Some(&p) });
    let fresh = dev
        .run(&world, |e| store.reauthenticate(e, base_slot, &inputs))
        .unwrap();
    (dev.fido.unstable, dev.chip.fail_delete) = (true, true);
    let bad = NewSlot {
        factors: &[TOUCH, SECURITY],
    };
    let err = dev
        .run(&world, |e| store.add(e, &mut rng, fresh, &bad))
        .unwrap_err();
    let issue = CleanupError::Keystore(KeyError::Unavailable);
    let cause = Some(ChangeCause::EnrollmentFailed);
    assert_eq!(err, ChangeError::EnclaveRollback { issue, cause });
    assert_eq!(dev.run(&world, pending_enclave_tags).unwrap().len(), 1);
    dev.chip.fail_delete = false;
    let kr = store.keyring().clone();
    let (reopened, _) = dev
        .run(&world, |e| {
            Store::open(e, &kr, base_slot, &inputs, MissingFloor::Refuse)
        })
        .unwrap();
    assert!(dev.chip.keys.is_empty() && reopened.cleanup_issue().is_none());
    assert!(world.0.borrow().durable_pending.is_none());
}

#[test]
fn enclave_rollback_keeps_its_cause() {
    let (mut dev, world, mut rng) = (Devices::default(), FakeWorld::new(), ScriptedEntropy::new());
    (dev.fido.unstable, dev.chip.sticky) = (true, true);
    let slot = NewSlot {
        factors: &[TOUCH, SECURITY],
    };
    let err = dev
        .run(&world, |e| {
            Store::create(e, &mut rng, Platform::Desktop, &slot)
        })
        .unwrap_err();
    assert_eq!(
        err,
        ChangeError::EnclaveRollback {
            issue: CleanupError::AliasStillPresent,
            cause: Some(ChangeCause::EnrollmentFailed),
        }
    );
    assert!(err.has_pending_enclave());
    assert_eq!(dev.run(&world, pending_enclave_tags).unwrap().len(), 1);
}

#[test]
fn both_rollbacks_failing_reports_both() {
    let (mut dev, world, mut rng) = (Devices::default(), FakeWorld::new(), ScriptedEntropy::new());
    let mut items = Items {
        fail_read: true,
        fail_delete: true,
        ..Default::default()
    };
    dev.chip.sticky = true;
    let slot = NewSlot {
        factors: &[TOUCH, NewFactor::Keychain],
    };
    let err = run_with_both(&world, &mut dev, &mut items, |e| {
        Store::create(e, &mut rng, Platform::Desktop, &slot)
    })
    .unwrap_err();
    let ChangeError::KeychainRollback {
        issue,
        cause,
        enclave_pending,
        ..
    } = err
    else {
        panic!("expected KeychainRollback, got {err:?}");
    };
    assert_eq!(issue, DeletionIssue::Keystore(KeyError::Unavailable));
    assert_eq!(cause, Some(ChangeCause::Keystore(KeyError::Unavailable)));
    assert!(enclave_pending);
    assert!(err.has_pending_enclave());
    assert_eq!(dev.run(&world, pending_enclave_tags).unwrap().len(), 1);
}

fn queue_fixed_touch_draws(rng: &mut ScriptedEntropy, prefix: &str) -> String {
    rng.queue(Draw::StoreId, vec![0x11; 16]);
    rng.queue(Draw::SlotId, vec![0x22; 16]);
    rng.queue(Draw::FactorSalt, vec![0x44; 32]);
    format!(
        "{prefix}.{}.{}.{}",
        "11".repeat(16),
        "22".repeat(16),
        "44".repeat(8)
    )
}

#[test]
fn a_panicking_enclave_deletion_does_not_block_the_keychain_item() {
    let (mut dev, world, mut rng) = (Devices::default(), FakeWorld::new(), ScriptedEntropy::new());
    let mut items = Items {
        fail_read: true,
        ..Default::default()
    };
    let touch_tag = queue_fixed_touch_draws(&mut rng, "org.openfrost.wallet.ks");
    dev.chip.panic_delete_tag = Some(touch_tag.clone());
    let slot = NewSlot {
        factors: &[TOUCH, NewFactor::Keychain],
    };
    let res = catch_unwind(AssertUnwindSafe(|| {
        run_with_both(&world, &mut dev, &mut items, |e| {
            Store::create(e, &mut rng, Platform::Desktop, &slot)
        })
    }));
    assert!(res.is_err());
    assert!(items.values.is_empty());
    assert_eq!(dev.chip.delete_calls, vec![touch_tag.clone()]);
    assert_eq!(
        dev.run(&world, pending_enclave_tags).unwrap(),
        vec![touch_tag]
    );
}

#[cfg(feature = "mac-signer")]
#[test]
fn a_panicking_enclave_deletion_does_not_block_the_other_keys_or_the_keychain_item() {
    let (mut dev, world, mut rng) = (Devices::default(), FakeWorld::new(), ScriptedEntropy::new());
    dev.fido.unstable = true;
    let touch_tag = queue_fixed_touch_draws(&mut rng, "org.openfrost.signer.ks");
    rng.queue(Draw::FactorSalt, vec![0x33; 32]);
    dev.chip.panic_delete_tag = Some(touch_tag.clone());
    let slot = NewSlot {
        factors: &[TOUCH, SECURITY],
    };
    let res = catch_unwind(AssertUnwindSafe(|| {
        dev.run(&world, |e| {
            Store::create(e, &mut rng, Platform::MacSigner, &slot)
        })
    }));
    assert!(res.is_err());
    let remaining: Vec<_> = dev.chip.keys.keys().cloned().collect();
    assert_eq!(remaining, vec![touch_tag.clone()]);
    assert_eq!(
        dev.chip
            .delete_calls
            .iter()
            .filter(|t| *t == &touch_tag)
            .count(),
        1
    );
    assert_eq!(
        dev.run(&world, pending_enclave_tags).unwrap(),
        vec![touch_tag]
    );
}

fn plant_two_extras(dev: &mut Devices, world: &FakeWorld, store: &Store) -> (String, String) {
    let hex = store.store_id().to_hex();
    let e1 = format!(
        "org.openfrost.wallet.ks.{hex}.{}.{}",
        "aa".repeat(16),
        "11".repeat(8)
    );
    let e2 = format!(
        "org.openfrost.wallet.ks.{hex}.{}.{}",
        "bb".repeat(16),
        "22".repeat(8)
    );
    dev.chip.create(&e1, EnclaveRole::TouchId).unwrap();
    dev.chip.create(&e2, EnclaveRole::TouchId).unwrap();
    let entries = vec![
        PendingEntry::created(e1.clone()),
        PendingEntry::created(e2.clone()),
    ];
    let rec = PendingRecord::new(
        Platform::Desktop,
        store.store_id(),
        PendingOrigin::Change,
        entries,
    )
    .unwrap();
    world.0.borrow_mut().volatile_pending = Some(rec.to_bytes());
    (e1, e2)
}

#[test]
fn settle_continues_past_a_panicking_entry() {
    let (mut dev, world, mut rng) = (Devices::default(), FakeWorld::new(), ScriptedEntropy::new());
    let p = pwd(b"desktop-panic-set");
    let (store, _, _) = create_desktop_touch_and_pwd(&mut dev, &world, &mut rng, &p);
    let live_tag = dev.chip.keys.keys().next().unwrap().clone();
    let (extra1, extra2) = plant_two_extras(&mut dev, &world, &store);
    dev.chip.panic_delete_tag = Some(extra1.clone());
    let (kr, inputs) = (store.keyring().clone(), Inputs { password: Some(&p) });
    let (opened, _) = dev
        .run(&world, |e| {
            Store::open(e, &kr, kr.slots()[0].id, &inputs, MissingFloor::Refuse)
        })
        .unwrap();
    assert_eq!(
        opened.cleanup_issue(),
        Some(CleanupError::Keystore(KeyError::Unavailable))
    );
    assert!(dev.chip.keys.contains_key(&live_tag) && dev.chip.keys.contains_key(&extra1));
    assert!(!dev.chip.keys.contains_key(&extra2));
    assert_eq!(dev.run(&world, pending_enclave_tags).unwrap(), vec![extra1]);
}
