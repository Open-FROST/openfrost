use crate::fakes::{FakeWorld, ScriptedEntropy};
use crate::keychain::fake::{watch_drops, Items};
use crate::keys::KEY_LEN;
use crate::{
    keychain_names, ChangeCause, ChangeError, Draw, EntropyError, FactorKind, FactorParams,
    FormatError, Inputs, KeyError, KeychainPendingCause, Keyring, MissingFloor, NewFactor, NewSlot,
    OpenError, Password, Platform, SlotConfigError, Store, HEADER_LEN,
};
use ofw_secret::{watch, Secret};

const MATERIAL: [u8; KEY_LEN] = [0xcd; KEY_LEN];
const ONLY: NewSlot<'static> = NewSlot {
    factors: &[NewFactor::Keychain],
};

fn assert_wiped(count: usize) {
    let drops = watch::take();
    assert_eq!(drops.len(), count);
    for drop in drops {
        let after = drop.after();
        assert_eq!(after.len, 0);
        assert_eq!(after.bytes.len(), drop.before().len());
        assert!(after.bytes.iter().all(|b| *b == 0));
    }
}

fn setup() -> (FakeWorld, Items, Keyring) {
    let world = FakeWorld::new();
    let mut items = Items::default();
    let mut rng = ScriptedEntropy::new();
    rng.queue(Draw::KeychainSecret, MATERIAL.to_vec());
    let store = items
        .run(&world, |env| {
            Store::create(env, &mut rng, Platform::Desktop, &ONLY)
        })
        .unwrap();
    assert_wiped(2);
    let kr = Keyring::parse(&store.keyring().to_bytes(), Platform::Desktop).unwrap();
    (world, items, kr)
}

fn open(
    world: &FakeWorld,
    items: &mut Items,
    kr: &Keyring,
    inputs: &Inputs<'_>,
) -> Result<Store, OpenError> {
    items
        .run(world, |env| {
            Store::open(env, kr, kr.slots()[0].id, inputs, MissingFloor::Refuse)
        })
        .map(|(store, _)| store)
}

#[test]
fn desktop_keychain_deposits_once_and_reads_again_for_each_open() {
    let _checks = watch_drops();
    let (world, mut items, kr) = setup();
    let slot = &kr.slots()[0];
    let entry = &slot.entries[0];
    assert_eq!(entry.kind, FactorKind::Keychain);
    assert_eq!(entry.params, FactorParams::None);
    let names = keychain_names(kr.header().store_id, slot.id, entry.salt);
    assert_eq!(items.deposited, [(names.clone(), entry.clone())]);
    assert!(items.values[names.account()].as_bytes() == MATERIAL);
    assert_eq!(items.reads, std::slice::from_ref(&names));
    let mut store = open(&world, &mut items, &kr, &Inputs::default()).unwrap();
    items
        .run(&world, |env| {
            store.reauthenticate(env, slot.id, &Inputs::default())
        })
        .unwrap();
    assert_eq!(items.reads, vec![names; 3]);
    assert_eq!(items.deposited.len(), 1);
    assert_wiped(2);
}

#[test]
fn keychain_rejects_bad_answers_and_wipes_them() {
    let _checks = watch_drops();
    let (world, mut items, kr) = setup();
    for len in [0, KEY_LEN - 1, KEY_LEN, KEY_LEN + 1] {
        items.reply = Some(Secret::zeroed(len));
        let err = open(&world, &mut items, &kr, &Inputs::default()).unwrap_err();
        let expected = if len == KEY_LEN {
            OpenError::WrapFailed
        } else {
            OpenError::FactorKey(KeyError::InvalidSecretLength)
        };
        assert_eq!(err, expected);
        assert_wiped(1);
    }
    items.values.clear();
    let err = open(&world, &mut items, &kr, &Inputs::default()).unwrap_err();
    assert_eq!(err, OpenError::FactorKey(KeyError::NotFound));
    assert_wiped(1);
}

fn mixed_store() -> (FakeWorld, Items, Store, Password) {
    let world = FakeWorld::new();
    let mut items = Items::default();
    let mut rng = ScriptedEntropy::new();
    let pwd = Password::from_bytes(b"first correct password").unwrap();
    let again = Password::from_bytes(b"first correct password").unwrap();
    let factors = [
        NewFactor::Keychain,
        NewFactor::Password {
            typed: &pwd,
            retyped: &again,
        },
    ];
    let spec = NewSlot { factors: &factors };
    let store = items
        .run(&world, |e| {
            Store::create(e, &mut rng, Platform::Desktop, &spec)
        })
        .unwrap();
    (world, items, store, pwd)
}

#[test]
fn password_and_keychain_share_a_slot_in_canonical_order() {
    let _checks = watch_drops();
    let (world, mut items, store, pwd) = mixed_store();
    let kr = Keyring::parse(&store.keyring().to_bytes(), Platform::Desktop).unwrap();
    let kinds: Vec<_> = kr.slots()[0].entries.iter().map(|e| e.kind).collect();
    assert_eq!(kinds, [FactorKind::Password, FactorKind::Keychain]);
    let missing = open(&world, &mut items, &kr, &Inputs::default()).unwrap_err();
    assert_eq!(missing, OpenError::MissingPassword);
    assert_eq!(items.reads.len(), 1);
    let inputs = Inputs {
        password: Some(&pwd),
    };
    let opened = open(&world, &mut items, &kr, &inputs).unwrap();
    assert!(bool::from(opened.master_key().ct_eq(store.master_key())));
    let wrong = Password::from_bytes(b"different password").unwrap();
    let bad = Inputs {
        password: Some(&wrong),
    };
    let error = open(&world, &mut items, &kr, &bad).unwrap_err();
    assert_eq!(error, OpenError::WrapFailed);
    items.reply = Some(Secret::zeroed(KEY_LEN));
    assert_eq!(
        open(&world, &mut items, &kr, &inputs).unwrap_err(),
        OpenError::WrapFailed
    );
    assert_wiped(5);
}

#[test]
fn keychain_is_desktop_only_and_unique_before_any_draw() {
    let world = FakeWorld::new();
    let mut items = Items::default();
    let mut rng = ScriptedEntropy::new();
    let dup = NewSlot {
        factors: &[NewFactor::Keychain, NewFactor::Keychain],
    };
    for (platform, spec, reason) in [
        (Platform::Phone, &ONLY, SlotConfigError::DisallowedFactor),
        (
            Platform::Desktop,
            &dup,
            SlotConfigError::DuplicateFactorKind,
        ),
    ] {
        let err = items
            .run(&world, |env| Store::create(env, &mut rng, platform, spec))
            .unwrap_err();
        assert_eq!(err, ChangeError::InvalidSlot(reason));
    }
    assert!(world.calls().is_empty() && rng.log().is_empty());
    assert!(items.deposited.is_empty());
}

#[test]
fn keychain_parser_rejects_parameters_and_the_phone_platform() {
    let _checks = watch_drops();
    let (_, _, kr) = setup();
    let mut bytes = kr.to_bytes();
    let offset = HEADER_LEN + crate::keys::ID_LEN + 1;
    assert_eq!(bytes[offset], FactorKind::Keychain.code());
    let params = offset + 1 + crate::keys::SALT_LEN;
    assert_eq!(&bytes[params..params + 2], &[0, 0]);
    bytes[params] = 1;
    assert_eq!(
        Keyring::parse(&bytes, Platform::Desktop),
        Err(FormatError::BadParamsLength)
    );
    bytes[5] = Platform::Phone.code();
    assert_eq!(
        Keyring::parse(&bytes, Platform::Phone),
        Err(FormatError::DisallowedFactorForPlatform)
    );
}

#[test]
fn keychain_round_trip_rolls_back_on_a_bad_read_or_a_later_draw_failure() {
    let _checks = watch_drops();
    for wrong in [true, false] {
        let world = FakeWorld::new();
        let mut items = Items::default();
        let mut rng = ScriptedEntropy::new();
        let expected = if wrong {
            items.reply = Some(Secret::zeroed(KEY_LEN));
            ChangeCause::EnrollmentFailed
        } else {
            fail_draw(&mut rng, Draw::WrapEphemeral);
            ChangeCause::Entropy(EntropyError)
        };
        let err = items
            .run(&world, |e| {
                Store::create(e, &mut rng, Platform::Desktop, &ONLY)
            })
            .unwrap_err();
        assert_eq!(err, ChangeError::NotCommitted(expected));
        assert!(world.0.borrow().durable_keyring.is_none());
        assert_eq!(items.deleted.len(), 1);
        assert!(items.values.is_empty());
        assert_wiped(if wrong { 2 } else { 1 });
    }
}

fn fail_draw(rng: &mut ScriptedEntropy, draw: Draw) {
    let mut probe = ScriptedEntropy::new();
    Items::default()
        .run(&FakeWorld::new(), |e| {
            Store::create(e, &mut probe, Platform::Desktop, &ONLY)
        })
        .unwrap();
    assert_wiped(2);
    let i = probe.log().iter().position(|(d, _)| *d == draw).unwrap();
    rng.fail_at(i);
}

mod cleanup;
mod entropy;
mod faults;
mod pending;
mod rollback;
mod unwind;
