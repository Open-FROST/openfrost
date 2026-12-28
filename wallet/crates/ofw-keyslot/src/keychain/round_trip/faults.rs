use super::*;

fn create_failure(items: &mut Items, rng: &mut ScriptedEntropy, expected: ChangeCause) {
    let world = FakeWorld::new();
    let err = items
        .run(&world, |e| Store::create(e, rng, Platform::Desktop, &ONLY))
        .unwrap_err();
    assert_eq!(err, ChangeError::NotCommitted(expected));
    assert!(world.0.borrow().durable_keyring.is_none());
    assert!(items.values.is_empty());
}

#[test]
fn keychain_failed_secret_draw_has_no_external_effects() {
    let _checks = watch_drops();
    let mut rng = ScriptedEntropy::new();
    fail_draw(&mut rng, Draw::KeychainSecret);
    let mut items = Items::default();
    create_failure(&mut items, &mut rng, ChangeCause::Entropy(EntropyError));
    assert!(items.deposited.is_empty() && items.reads.is_empty() && items.deleted.is_empty());
    assert_wiped(1);
}

#[test]
fn keychain_write_refusal_skips_read_and_delete() {
    let _checks = watch_drops();
    let mut items = Items {
        fail_write: true,
        ..Default::default()
    };
    let mut rng = ScriptedEntropy::new();
    create_failure(
        &mut items,
        &mut rng,
        ChangeCause::Keystore(KeyError::Unavailable),
    );
    assert_eq!(items.deposited.len(), 1);
    assert!(items.reads.is_empty() && items.deleted.is_empty());
    assert_wiped(1);
}

#[test]
fn keychain_deposit_collision_preserves_the_original_item() {
    let _checks = watch_drops();
    let (_, mut items, _) = setup();
    let names = items.deposited[0].0.clone();
    assert!(items.values[names.account()].as_bytes() == MATERIAL);
    items.reads.clear();
    items.deposited.clear();
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let err = items
        .run(&world, |e| {
            Store::create(e, &mut rng, Platform::Desktop, &ONLY)
        })
        .unwrap_err();
    let cause = ChangeCause::Keystore(KeyError::Unavailable);
    assert_eq!(err, ChangeError::NotCommitted(cause));
    let (_, attempted) = rng
        .drawn()
        .iter()
        .find(|(d, _)| *d == Draw::KeychainSecret)
        .unwrap();
    assert!(attempted.as_bytes() != MATERIAL);
    assert_eq!(items.deposited.len(), 1);
    assert_eq!(items.deposited[0].0, names);
    assert!(items.reads.is_empty() && items.deleted.is_empty());
    assert_eq!(items.values.len(), 1);
    assert!(items.values[names.account()].as_bytes() == MATERIAL);
    assert!(world.0.borrow().durable_keyring.is_none());
    assert_wiped(1);
}

#[test]
fn keychain_reread_errors_undo_only_the_new_deposit() {
    let _checks = watch_drops();
    for fail_read in [true, false] {
        let mut items = Items {
            fail_read,
            reply: (!fail_read).then(|| Secret::zeroed(KEY_LEN - 1)),
            ..Default::default()
        };
        let cause = if fail_read {
            KeyError::Unavailable
        } else {
            KeyError::InvalidSecretLength
        };
        create_failure(
            &mut items,
            &mut ScriptedEntropy::new(),
            ChangeCause::Keystore(cause),
        );
        assert_eq!(items.deleted.len(), 1);
        assert_eq!(items.deleted[0], items.deposited[0].0);
        assert_wiped(2);
    }
}

#[test]
fn keychain_missing_adapter_fails_closed_on_create_and_open() {
    let _checks = watch_drops();
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let err = world
        .with_env(true, |e| {
            Store::create(e, &mut rng, Platform::Desktop, &ONLY)
        })
        .unwrap_err();
    assert_eq!(
        err,
        ChangeError::NotCommitted(ChangeCause::Keystore(KeyError::Unavailable))
    );
    assert!(rng.log().is_empty());
    assert_wiped(0);
    let (world, _, kr) = setup();
    let err = world
        .with_env(true, |e| {
            Store::open(
                e,
                &kr,
                kr.slots()[0].id,
                &Inputs::default(),
                MissingFloor::Refuse,
            )
        })
        .unwrap_err();
    assert_eq!(err, OpenError::FactorKey(KeyError::Unavailable));
    assert_wiped(0);
}

/// In reversed input order another salt may fail while the first secret is still held.
/// By the time the wrap requests entropy, the deposit buffer must already be gone.
#[derive(Default)]
struct ObserveDeposit {
    inner: ScriptedEntropy,
    fail_second_salt: bool,
}

impl crate::Entropy for ObserveDeposit {
    fn fill(&mut self, draw: Draw, out: &mut [u8]) -> Result<(), EntropyError> {
        if self.fail_second_salt
            && draw == Draw::FactorSalt
            && self
                .inner
                .log()
                .iter()
                .any(|(d, _)| *d == Draw::KeychainSecret)
        {
            return Err(EntropyError);
        }
        if draw == Draw::WrapEphemeral {
            assert_wiped(1);
        }
        self.inner.fill(draw, out)
    }
}

#[test]
fn keychain_secret_wipes_if_the_next_factor_salt_fails() {
    let _checks = watch_drops();
    let mut rng = ObserveDeposit {
        fail_second_salt: true,
        ..Default::default()
    };
    let mut items = Items::default();
    let typed = Password::from_bytes(b"first correct password").unwrap();
    let again = Password::from_bytes(b"first correct password").unwrap();
    let factors = [
        NewFactor::Keychain,
        NewFactor::Password {
            typed: &typed,
            retyped: &again,
        },
    ];
    let spec = NewSlot { factors: &factors };
    let err = items
        .run(&FakeWorld::new(), |e| {
            Store::create(e, &mut rng, Platform::Desktop, &spec)
        })
        .unwrap_err();
    assert_eq!(
        err,
        ChangeError::NotCommitted(ChangeCause::Entropy(EntropyError))
    );
    assert!(items.deposited.is_empty() && items.deleted.is_empty());
    assert_wiped(1);
}

#[test]
fn keychain_uncertain_rename_preserves_the_item_but_wipes_both_buffers() {
    let _checks = watch_drops();
    let world = FakeWorld::new();
    world.0.borrow_mut().fail_replace_after_rename = true;
    let mut items = Items::default();
    let mut rng = ObserveDeposit::default();
    let err = items
        .run(&world, |e| {
            Store::create(e, &mut rng, Platform::Desktop, &ONLY)
        })
        .unwrap_err();
    let cause = super::pending::assert_deposit_reported(err, &items);
    assert!(matches!(cause, KeychainPendingCause::Uncertain(_)));
    assert!(items.deleted.is_empty());
    assert_eq!(items.values.len(), 1);
    assert_wiped(1);
    let bytes = world.0.borrow().volatile_keyring.clone().unwrap();
    let kr = Keyring::parse(&bytes, Platform::Desktop).unwrap();
    let inputs = Inputs::default();
    items
        .run(&world, |env| {
            Store::open(env, &kr, kr.slots()[0].id, &inputs, MissingFloor::Accept)
        })
        .unwrap();
    assert_wiped(1);
}

#[test]
fn oversized_native_item_only_uses_a_fixed_read_buffer() {
    let _checks = watch_drops();
    let (world, mut items, kr) = setup();
    let name = items.deposited[0].0.account();
    items
        .values
        .insert(name.into(), Secret::zeroed(KEY_LEN * 128));
    let err = open(&world, &mut items, &kr, &Inputs::default()).unwrap_err();
    assert_eq!(err, OpenError::FactorKey(KeyError::InvalidSecretLength));
    let drops = watch::take();
    assert_eq!(drops.len(), 1);
    assert_eq!(drops[0].before().len(), KEY_LEN);
    let after = drops[0].after();
    assert_eq!(after.bytes.len(), KEY_LEN);
    assert!(after.bytes.iter().all(|b| *b == 0));
}

#[test]
fn keychain_adapter_unwind_wipes_deposit_and_read_buffers() {
    let _checks = watch_drops();
    for during_read in [true, false] {
        let world = FakeWorld::new();
        let mut items = Items {
            panic_deposit: !during_read,
            panic_read: during_read,
            ..Default::default()
        };
        let mut rng = ScriptedEntropy::new();
        let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            items.run(&world, |env| {
                Store::create(env, &mut rng, Platform::Desktop, &ONLY)
            })
        }));
        assert!(panic.is_err());
        assert_wiped(if during_read { 2 } else { 1 });
        assert!(items.values.is_empty());
        assert_eq!(items.deleted.len(), usize::from(during_read));
        assert!(world.0.borrow().states.is_empty());
        assert!(world.0.borrow().durable_keyring.is_none());
    }
}
