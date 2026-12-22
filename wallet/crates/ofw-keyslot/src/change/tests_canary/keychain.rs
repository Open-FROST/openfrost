use super::*;

fn mixed_slot(pwd: &Password) -> [NewFactor<'_>; 2] {
    [
        NewFactor::Keychain,
        NewFactor::Password {
            typed: pwd,
            retyped: pwd,
        },
    ]
}

fn check_deposit(
    world: &FakeWorld,
    items: &Items,
    rng: &ScriptedEntropy,
    store: &Store,
    pwd: &Password,
    secrets: &mut Vec<Secret>,
) {
    let slot = &store.keyring().slots()[0];
    let (names, entry) = items.deposited.last().unwrap();
    assert_eq!(entry, &slot.entries[1]);
    assert_eq!(
        names,
        &crate::keychain_names(store.store_id(), slot.id, entry.salt)
    );
    let (_, drawn) = rng
        .drawn()
        .iter()
        .rfind(|(d, _)| *d == Draw::KeychainSecret)
        .unwrap();
    assert!(items.values[names.account()].as_bytes() == drawn.as_bytes());
    let mut encoded = Vec::new();
    entry.write_to(&mut encoded);
    assert!(items.outward.contains(&encoded));
    collect_store_secrets(world, store, &[(slot.id, pwd)], Some(items), secrets);
}

fn check_calls(items: &Items, rng: &ScriptedEntropy) {
    let draws = rng
        .drawn()
        .iter()
        .filter(|(d, _)| *d == Draw::KeychainSecret)
        .count();
    assert_eq!(draws, 2);
    assert_eq!(items.deposited.len(), draws);
    let first = &items.deposited[0].0;
    let second = &items.deposited[1].0;
    assert_eq!(items.deleted, std::slice::from_ref(first));
    // Both slots have one deposit and two reads. The first also has delete and contains.
    for (names, calls) in [(first, 5), (second, 3)] {
        for value in [names.account(), names.application_tag()] {
            let count = items
                .outward
                .iter()
                .filter(|v| v.as_slice() == value.as_bytes())
                .count();
            assert_eq!(count, calls);
        }
    }
}

fn replace_and_open(
    env: &mut crate::Env<'_>,
    store: &mut Store,
    rng: &mut ScriptedEntropy,
    pwd: &Password,
    spec: &NewSlot<'_>,
) -> Store {
    let inputs = Inputs {
        password: Some(pwd),
    };
    let old = store.slot_ids()[0];
    let fresh = store.reauthenticate(env, old, &inputs).unwrap();
    let new = store.replace(env, rng, fresh, old, spec).unwrap();
    Store::open(env, store.keyring(), new, &inputs, MissingFloor::Refuse)
        .unwrap()
        .0
}

#[test]
fn keychain_canary_crosses_the_platform_boundary_only_at_deposit() {
    let world = FakeWorld::new();
    let mut items = Items::default();
    let mut rng = ScriptedEntropy::new();
    let pwd = Password::from_bytes(b"mixed desktop canary").unwrap();
    let mut secrets = vec![Secret::from_bytes(pwd.as_bytes())];
    let spec = NewSlot {
        factors: &mixed_slot(&pwd),
    };
    let mut store = items
        .run(&world, |e| {
            Store::create(e, &mut rng, Platform::Desktop, &spec)
        })
        .unwrap();
    check_deposit(&world, &items, &rng, &store, &pwd, &mut secrets);
    let reopened = items.run(&world, |e| {
        replace_and_open(e, &mut store, &mut rng, &pwd, &spec)
    });
    check_deposit(&world, &items, &rng, &reopened, &pwd, &mut secrets);
    check_calls(&items, &rng);
    world.0.borrow_mut().outward.append(&mut items.outward);
    collect_entropy_secrets(&rng, &mut secrets);
    assert_no_secret_leaked(&world, secrets.iter().map(Secret::as_bytes));
}
