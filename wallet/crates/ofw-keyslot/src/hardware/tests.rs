use super::fake::{Devices, SECURITY, TOUCH};
use crate::fakes::{FakeWorld, ScriptedEntropy};
use crate::*;

fn desktop(dev: &mut Devices, world: &FakeWorld, rng: &mut ScriptedEntropy) -> Store {
    let slot = NewSlot {
        factors: &[TOUCH, SECURITY],
    };
    dev.run(world, |env| {
        Store::create(env, rng, Platform::Desktop, &slot)
    })
    .unwrap()
}

#[test]
fn hardware_round_trip_and_removal() {
    let (mut dev, world, mut rng) = (Devices::default(), FakeWorld::new(), ScriptedEntropy::new());
    let store = desktop(&mut dev, &world, &mut rng);
    let kr = store.keyring();
    let id = kr.slots()[0].id;
    assert_eq!(dev.fido.assertions.len(), 2);
    assert_eq!(dev.chip.peers.len(), 2);
    assert_eq!(dev.chip.peers[0], dev.chip.peers[1]);
    let inputs = Inputs::default();
    let (mut opened, proof) = dev
        .run(&world, |e| {
            Store::open(e, kr, id, &inputs, MissingFloor::Refuse)
        })
        .unwrap();
    assert!(bool::from(store.master_key().ct_eq(opened.master_key())));
    let new = NewSlot { factors: &[TOUCH] };
    let other = dev
        .run(&world, |e| opened.add(e, &mut rng, proof, &new))
        .unwrap();
    assert_eq!(dev.chip.keys.len(), 2);
    let fresh = dev
        .run(&world, |e| opened.reauthenticate(e, other, &inputs))
        .unwrap();
    dev.run(&world, |e| opened.remove(e, &mut rng, fresh, id, &[other]))
        .unwrap();
    assert_eq!(dev.chip.keys.len(), 1);
    let tag = dev.chip.keys.keys().next().unwrap();
    assert!(tag.contains(&other.to_hex()));
}

#[test]
fn failed_second_exchange_retires_new_enclave_key() {
    let (mut dev, world, mut rng) = (Devices::default(), FakeWorld::new(), ScriptedEntropy::new());
    dev.fido.unstable = true;
    let new = NewSlot {
        factors: &[TOUCH, SECURITY],
    };
    let error = dev
        .run(&world, |env| {
            Store::create(env, &mut rng, Platform::Desktop, &new)
        })
        .unwrap_err();
    assert_eq!(
        error,
        ChangeError::NotCommitted(ChangeCause::EnrollmentFailed)
    );
    assert_eq!(dev.fido.assertions.len(), 2);
    assert!(dev.chip.keys.is_empty());
    assert!(world.0.borrow().volatile_keyring.is_none());
}

#[test]
fn wrong_enclave_identity_fails_before_ecdh() {
    let (mut dev, world, mut rng) = (Devices::default(), FakeWorld::new(), ScriptedEntropy::new());
    let mut store = desktop(&mut dev, &world, &mut rng);
    let id = store.slot_ids()[0];
    dev.chip.mismatch = true;
    let error = dev
        .run(&world, |e| store.reauthenticate(e, id, &Inputs::default()))
        .unwrap_err();
    assert_eq!(error, OpenError::FactorKey(KeyError::Voided));
    assert_eq!(dev.chip.peers.len(), 2);
}

#[test]
fn repeated_keys_are_sorted_and_bounded() {
    let (mut dev, world, mut rng) = (Devices::default(), FakeWorld::new(), ScriptedEntropy::new());
    let too_many = NewSlot {
        factors: &[SECURITY, SECURITY, SECURITY, SECURITY, SECURITY],
    };
    assert!(matches!(
        dev.run(&world, |e| Store::create(
            e,
            &mut rng,
            Platform::Phone,
            &too_many
        )),
        Err(ChangeError::InvalidSlot(_))
    ));
    assert!(rng.log().is_empty());
    let four = NewSlot {
        factors: &[SECURITY, SECURITY, SECURITY, SECURITY],
    };
    for byte in (1..=4).rev() {
        rng.queue(Draw::FactorSalt, vec![byte; 32]);
    }
    dev.run(&world, |e| {
        Store::create(e, &mut rng, Platform::Phone, &four)
    })
    .unwrap();
    assert_eq!(dev.fido.assertions, [1, 2, 3, 4, 1, 2, 3, 4]);
}

#[test]
fn malformed_credential_never_reaches_first_assertion() {
    let (mut dev, world, mut rng) = (Devices::default(), FakeWorld::new(), ScriptedEntropy::new());
    dev.fido.oversize = true;
    let slot = NewSlot {
        factors: &[SECURITY],
    };
    let result = dev.run(&world, |e| {
        Store::create(e, &mut rng, Platform::Desktop, &slot)
    });
    assert!(matches!(
        result,
        Err(ChangeError::NotCommitted(ChangeCause::ValidationFailed))
    ));
    assert!(dev.fido.assertions.is_empty());
}

#[test]
fn short_ecdh_fails_before_commit_and_rolls_back_the_key() {
    let (mut dev, world, mut rng) = (Devices::default(), FakeWorld::new(), ScriptedEntropy::new());
    dev.chip.short = true;
    let slot = NewSlot { factors: &[TOUCH] };
    let result = dev.run(&world, |env| {
        Store::create(env, &mut rng, Platform::Desktop, &slot)
    });
    let cause = ChangeCause::Keystore(KeyError::InvalidSecretLength);
    assert_eq!(result.unwrap_err(), ChangeError::NotCommitted(cause));
    assert!(dev.chip.keys.is_empty());
    assert!(world.0.borrow().volatile_keyring.is_none());
}

#[test]
fn failed_retirement_locks_the_committed_session() {
    let (mut dev, world, mut rng) = (Devices::default(), FakeWorld::new(), ScriptedEntropy::new());
    let mut store = desktop(&mut dev, &world, &mut rng);
    let old = store.slot_ids()[0];
    let fresh = dev
        .run(&world, |e| store.reauthenticate(e, old, &Inputs::default()))
        .unwrap();
    dev.chip.sticky = true;
    let slot = NewSlot {
        factors: &[SECURITY],
    };
    let err = dev
        .run(&world, |e| store.replace(e, &mut rng, fresh, old, &slot))
        .unwrap_err();
    assert_eq!(err, ChangeError::Cleanup(CleanupIssue::AliasStillPresent));
    assert!(store.is_locked());
    assert!(!store.slot_ids().contains(&old));
}

#[test]
fn uncertain_rename_preserves_the_new_enclave_key() {
    let (mut dev, world, mut rng) = (Devices::default(), FakeWorld::new(), ScriptedEntropy::new());
    world.0.borrow_mut().fail_replace_after_rename = true;
    let slot = NewSlot { factors: &[TOUCH] };
    let result = dev.run(&world, |e| {
        Store::create(e, &mut rng, Platform::Desktop, &slot)
    });
    assert!(matches!(result, Err(ChangeError::Uncertain(_))));
    assert_eq!(dev.chip.keys.len(), 1);
}
