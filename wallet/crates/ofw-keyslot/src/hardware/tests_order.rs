//! Enrollment creates credentials in the order the caller asked for them.

use super::fake::{Devices, SECURITY};
use crate::fakes::{FakeWorld, ScriptedEntropy};
use crate::*;

#[test]
fn security_keys_get_their_credentials_in_the_callers_order() {
    let (mut dev, world, mut rng) = (Devices::default(), FakeWorld::new(), ScriptedEntropy::new());
    let slot = NewSlot {
        factors: &[
            NewFactor::SecurityKey { require_uv: true },
            NewFactor::SecurityKey { require_uv: false },
        ],
    };
    for byte in [2, 1] {
        rng.queue(Draw::FactorSalt, vec![byte; 32]);
    }
    let store = dev
        .run(&world, |e| {
            Store::create(e, &mut rng, Platform::Phone, &slot)
        })
        .unwrap();
    // The user presents the first device first, although its salt sorts last.
    assert_eq!(dev.fido.created, [(2, true), (1, false)]);
    let held: Vec<_> = store.keyring().slots()[0]
        .entries
        .iter()
        .map(|entry| match &entry.params {
            FactorParams::SecurityKey(key) => (entry.salt, key.credential_id[0], key.uv),
            other => panic!("{other:?}"),
        })
        .collect();
    let first = (Salt::new([1; 32]), 1, FidoUv::Off);
    assert_eq!(held, [first, (Salt::new([2; 32]), 2, FidoUv::Pin)]);
}

#[test]
fn equal_salts_make_no_credential() {
    let (mut dev, world, mut rng) = (Devices::default(), FakeWorld::new(), ScriptedEntropy::new());
    let slot = NewSlot {
        factors: &[SECURITY, NewFactor::PhonePin, SECURITY],
    };
    for _ in 0..3 {
        rng.queue(Draw::FactorSalt, vec![7; 32]);
    }
    let err = dev
        .run(&world, |e| {
            Store::create(e, &mut rng, Platform::Phone, &slot)
        })
        .unwrap_err();
    let cause = ChangeCause::ValidationFailed;
    assert_eq!(err, ChangeError::NotCommitted(cause));
    assert!(dev.fido.created.is_empty());
}
