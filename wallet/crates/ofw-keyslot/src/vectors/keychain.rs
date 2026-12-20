//! Exercise the native calls as well as the fixed outputs in the derivation vectors.

use super::{parse_cases, Case};
use crate::fakes::{FakeWorld, ScriptedEntropy};
use crate::keychain::fake::Items;
use crate::{Draw, Inputs, MissingFloor, NewFactor, NewSlot, Password, Platform, Store};

fn vector_draws(case: &Case) -> ScriptedEntropy {
    let mut rng = ScriptedEntropy::new();
    for (draw, field) in [
        (Draw::StoreId, "store_id"),
        (Draw::SenderKey, "sender_ikm"),
        (Draw::SlotId, "slot_id"),
        (Draw::FactorSalt, "keychain_salt"),
        (Draw::KeychainSecret, "keychain_secret"),
        (Draw::FactorSalt, "password_salt"),
    ] {
        rng.queue(draw, case.hex(field));
    }
    rng
}

fn enroll(case: &Case, items: &mut Items, world: &FakeWorld, pwd: &Password) -> Store {
    let mut rng = vector_draws(case);
    let again = Password::from_bytes(&case.hex("password")).unwrap();
    let factors = [
        NewFactor::Keychain,
        NewFactor::Password {
            typed: pwd,
            retyped: &again,
        },
    ];
    let spec = NewSlot { factors: &factors };
    items
        .run(world, |env| {
            Store::create(env, &mut rng, Platform::Desktop, &spec)
        })
        .unwrap()
}

fn mixed_slot_case() -> Case {
    parse_cases(include_str!("../../tests/vectors/derive.txt"))
        .into_iter()
        .find(|c| c.name == "desktop-password-keychain")
        .expect("missing a native password and keychain vector")
}

#[test]
fn vector_keychain_with_password() {
    let case = mixed_slot_case();
    let world = FakeWorld::new();
    let mut items = Items::default();
    let pwd = Password::from_bytes(&case.hex("password")).unwrap();
    let store = enroll(&case, &mut items, &world, &pwd);
    let kr = store.keyring();
    let slot = &kr.slots()[0];
    assert_eq!(
        kr.header().static_bytes().as_slice(),
        case.hex("static_header")
    );
    assert_eq!(slot.description(), case.hex("description"));
    let names = &items.deposited[0].0;
    assert_eq!(names.account(), case.raw("account"));
    assert_eq!(names.application_tag(), case.raw("application_tag"));
    assert!(items.values[names.account()].as_bytes() == case.hex("keychain_secret"));
    let inputs = Inputs {
        password: Some(&pwd),
    };
    let (opened, _) = items
        .run(&world, |e| {
            Store::open(e, kr, slot.id, &inputs, MissingFloor::Refuse)
        })
        .unwrap();
    assert!(opened.slot_set().slots[0].recipient_pk.bytes() == case.hex("pk"));
    assert!(bool::from(opened.master_key().ct_eq(store.master_key())));
}
