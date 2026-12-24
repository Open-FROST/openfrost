//! The Mac signer refuses every operation without a version floor backend.

use crate::commit::finish_floor_only_step_seven;
use crate::fakes::{FakeWorld, ScriptedEntropy};
use crate::hardware::fake::{Devices, SECURITY};
use crate::*;

const MAC: Platform = Platform::MacSigner;
const UNAVAILABLE: FloorError = FloorError::Unavailable;

fn store_without_floor() -> (Devices, FakeWorld, ScriptedEntropy, Store) {
    let (mut dev, world, mut rng) = (Devices::default(), FakeWorld::new(), ScriptedEntropy::new());
    let slot = NewSlot {
        factors: &[SECURITY],
    };
    let store = dev
        .run(&world, |e| Store::create(e, &mut rng, MAC, &slot))
        .unwrap();
    dev.no_floor = true;
    (dev, world, rng, store)
}

#[test]
fn mac_create_without_a_floor_backend_makes_nothing() {
    let (mut dev, world, mut rng) = (Devices::default(), FakeWorld::new(), ScriptedEntropy::new());
    dev.no_floor = true;
    let slot = NewSlot {
        factors: &[SECURITY],
    };
    let err = dev
        .run(&world, |e| Store::create(e, &mut rng, MAC, &slot))
        .unwrap_err();
    assert_eq!(err, ChangeError::FloorUnreadable(UNAVAILABLE));
    assert_eq!(dev.chip.create_calls, 0);
    let w = world.0.borrow();
    assert!(w.states.is_empty() && w.volatile_pending.is_none() && w.volatile_keyring.is_none());
}

#[test]
fn mac_open_of_a_restored_older_keyring_without_a_floor_backend_refuses() {
    let (mut dev, world, mut rng, mut store) = store_without_floor();
    let old = store.keyring().clone();
    dev.no_floor = false;
    dev.run(&world, |e| store.rekey(e, &mut rng, Rekey::Monthly))
        .unwrap();
    assert_eq!(store.generation(), 2);
    dev.no_floor = true;
    world.0.borrow_mut().volatile_keyring = Some(old.to_bytes());
    let (keys, prompts) = (dev.chip.keys.len(), dev.fido.assertions.len());
    for missing in [MissingFloor::Refuse, MissingFloor::Accept] {
        let err = dev
            .run(&world, |e| {
                Store::open(e, &old, old.slots()[0].id, &Inputs::default(), missing)
            })
            .unwrap_err();
        assert_eq!(err, OpenError::FloorUnreadable(UNAVAILABLE));
    }
    assert_eq!(dev.chip.keys.len(), keys);
    assert_eq!(dev.fido.assertions.len(), prompts);
}

#[test]
fn mac_changes_without_a_floor_backend_commit_nothing() {
    let (mut dev, world, mut rng, mut store) = store_without_floor();
    let before = store.keyring().to_bytes();
    let err = dev
        .run(&world, |e| store.rekey(e, &mut rng, Rekey::Monthly))
        .unwrap_err();
    assert_eq!(err, ChangeError::FloorUnreadable(UNAVAILABLE));
    assert!(store.is_locked());
    assert_eq!(world.0.borrow().volatile_keyring, Some(before));
    assert_eq!(dev.chip.keys.len(), 1);
}

#[test]
fn mac_floor_raises_without_a_backend_report_the_missing_floor() {
    let (mut dev, world, _, mut store) = store_without_floor();
    let (id, generation) = (store.store_id(), store.generation());
    let step_seven = dev.run(&world, |e| {
        finish_floor_only_step_seven(e, MAC, id, generation)
    });
    let want = ChangeError::Cleanup(CleanupIssue::Floor(UNAVAILABLE));
    assert_eq!(step_seven, Err(want));
    let cleanup = dev.run(&world, |e| store.raise_desktop_floor(e));
    assert_eq!(cleanup, Err(CleanupError::Floor(UNAVAILABLE)));
    assert!(store.is_locked());
}
