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
    let mut rng = ScriptedEntropy::new();
    fail_draw(&mut rng, Draw::KeychainSecret);
    let mut items = Items::default();
    create_failure(&mut items, &mut rng, ChangeCause::Entropy(EntropyError));
    assert!(items.deposited.is_empty() && items.reads.is_empty() && items.deleted.is_empty());
    assert_wiped(1);
}

#[test]
fn keychain_deposit_error_never_deletes_a_preexisting_item() {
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
fn keychain_reread_errors_undo_only_the_new_deposit() {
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
        assert_wiped(if fail_read { 1 } else { 2 });
    }
}

#[test]
fn keychain_missing_adapter_fails_closed_on_create_and_open() {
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
    assert_wiped(1);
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
