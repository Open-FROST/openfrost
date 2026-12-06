use super::{NewFactor, NewSlot, Rekey};
use crate::entropy::Draw;
use crate::fakes::{FakeWorld, ScriptedEntropy};
use crate::format::{FactorKind, Platform};
use crate::keys::SlotId;
use crate::open::{Inputs, MissingFloor};
use crate::password::Password;
use crate::platform::{binding_alias, factor_alias, state_dir_name};
use crate::store::{start, Start, Store};

pub(super) fn open_phone(
    world: &FakeWorld,
    slot: SlotId,
    pwd: Option<&Password>,
) -> (Store, crate::Fresh) {
    let Start::Keyring(kr) = world
        .with_env(false, |env| start(env, Platform::Phone))
        .unwrap()
    else {
        panic!("expected phone keyring");
    };
    let inputs = Inputs { password: pwd };
    world
        .with_env(false, |env| {
            Store::open(env, &kr, slot, &inputs, MissingFloor::Refuse)
        })
        .expect("phone slot opens")
}

pub(super) fn reauth_phone(
    world: &FakeWorld,
    store: &mut Store,
    slot: SlotId,
    pwd: Option<&Password>,
) -> crate::Fresh {
    let inputs = Inputs { password: pwd };
    world
        .with_env(false, |env| store.reauthenticate(env, slot, &inputs))
        .expect("phone slot reauthenticates")
}

fn create_pin_store(world: &FakeWorld, rng: &mut ScriptedEntropy) -> (Store, SlotId) {
    let first = NewSlot {
        factors: &[NewFactor::PhonePin],
    };
    let store = world
        .with_env(false, |env| {
            Store::create(env, rng, Platform::Phone, &first)
        })
        .expect("create phone store");
    let slot_pin = store.slot_ids()[0];
    (store, slot_pin)
}

const CREATE_DRAWS: &[(Draw, usize)] = &[
    (Draw::StoreId, 16),
    (Draw::SenderKey, 32),
    (Draw::MasterKey, 32),
    (Draw::BindingId, 16),
    (Draw::SlotId, 16),
    (Draw::FactorSalt, 32),
    (Draw::WrapEphemeral, 32),
    (Draw::SlotSetR, 32),
];

const ADD_DRAWS: &[(Draw, usize)] = &[
    (Draw::SlotId, 16),
    (Draw::FactorSalt, 32),
    (Draw::FactorSalt, 32),
    (Draw::WrapEphemeral, 32),
    (Draw::WrapEphemeral, 32),
    (Draw::SlotSetR, 32),
];

const REPLACE_DRAWS: &[(Draw, usize)] = &[
    (Draw::MasterKey, 32),
    (Draw::BindingId, 16),
    (Draw::SlotId, 16),
    (Draw::FactorSalt, 32),
    (Draw::WrapEphemeral, 32),
    (Draw::WrapEphemeral, 32),
    (Draw::SlotSetR, 32),
];

const REMOVE_DRAWS: &[(Draw, usize)] = &[
    (Draw::MasterKey, 32),
    (Draw::BindingId, 16),
    (Draw::WrapEphemeral, 32),
    (Draw::SlotSetR, 32),
];

fn add_fp_pwd_slot(
    world: &FakeWorld,
    store: &mut Store,
    rng: &mut ScriptedEntropy,
    slot_pin: SlotId,
    pwd: &Password,
) -> SlotId {
    let fresh = reauth_phone(world, store, slot_pin, None);
    let factors = [
        NewFactor::Password {
            typed: pwd,
            retyped: pwd,
        },
        NewFactor::Fingerprint,
    ];
    rng.clear_log();
    let id = world
        .with_env(false, |env| {
            store.add(env, rng, fresh, &NewSlot { factors: &factors })
        })
        .expect("add second slot");
    assert_eq!(rng.log(), ADD_DRAWS);
    id
}

fn check_monthly_rekey(world: &FakeWorld, store: &mut Store, rng: &mut ScriptedEntropy) {
    let bind_g1 = store.binding_id();
    rng.clear_log();
    world
        .with_env(false, |env| store.rekey(env, rng, Rekey::Monthly))
        .expect("monthly rekey");
    assert_eq!((store.generation(), store.state_gen()), (3, 3));
    assert_ne!(store.binding_id(), bind_g1);
    assert!(!world
        .0
        .borrow()
        .keystore
        .contains_key(&binding_alias(bind_g1)));
    assert!(!world.0.borrow().states.contains_key(&state_dir_name(1)));
    assert_eq!(
        rng.log(),
        &[
            (Draw::MasterKey, 32),
            (Draw::BindingId, 16),
            (Draw::WrapEphemeral, 32),
            (Draw::WrapEphemeral, 32),
            (Draw::SlotSetR, 32),
        ]
    );
}

fn check_other_rekeys(
    world: &FakeWorld,
    store: &mut Store,
    rng: &mut ScriptedEntropy,
    slot_pin: SlotId,
    slot_fp_pwd: SlotId,
    pwd: &Password,
) {
    world
        .with_env(false, |env| store.rekey(env, rng, Rekey::BackupConfirmed))
        .expect("backup confirmed rekey");
    let f1 = reauth_phone(world, store, slot_pin, None);
    world
        .with_env(false, |env| store.rekey(env, rng, Rekey::Requested(f1)))
        .expect("requested rekey");
    let f2 = reauth_phone(world, store, slot_fp_pwd, Some(pwd));
    world
        .with_env(false, |env| store.rekey(env, rng, Rekey::DateRecovery(f2)))
        .expect("date recovery rekey");
    assert_eq!(store.generation(), 6);
}

fn fingerprint_alias_for(store: &Store, slot_id: SlotId) -> String {
    let salt = store
        .keyring()
        .slots()
        .iter()
        .find(|s| s.id == slot_id)
        .unwrap()
        .entries
        .iter()
        .find(|e| e.kind == FactorKind::Fingerprint)
        .unwrap()
        .salt;
    factor_alias(slot_id, FactorKind::Fingerprint, salt)
}

fn check_replace_slot(
    world: &FakeWorld,
    store: &mut Store,
    rng: &mut ScriptedEntropy,
    slot_pin: SlotId,
    slot_fp_pwd: SlotId,
    pwd_b: &Password,
) -> SlotId {
    let old_fp_alias = fingerprint_alias_for(store, slot_fp_pwd);
    let fresh = reauth_phone(world, store, slot_pin, None);
    let factors = [NewFactor::Password {
        typed: pwd_b,
        retyped: pwd_b,
    }];
    let spec = NewSlot { factors: &factors };
    rng.clear_log();
    let id = world
        .with_env(false, |env| {
            store.replace(env, rng, fresh, slot_fp_pwd, &spec)
        })
        .expect("replace slot");
    assert!(!world.0.borrow().keystore.contains_key(&old_fp_alias));
    assert_eq!(rng.log(), REPLACE_DRAWS);
    let _ = open_phone(&world.snapshot(), id, Some(pwd_b));
    let _ = open_phone(&world.snapshot(), slot_pin, None);
    id
}

fn check_remove_slot(
    world: &FakeWorld,
    store: &mut Store,
    rng: &mut ScriptedEntropy,
    slot_pin: SlotId,
    slot_pwd_b: SlotId,
    pwd_b: &Password,
) {
    let fresh = reauth_phone(world, store, slot_pwd_b, Some(pwd_b));
    rng.clear_log();
    world
        .with_env(false, |env| {
            store.remove(env, rng, fresh, slot_pin, &[slot_pwd_b])
        })
        .expect("remove slot_pin");
    assert_eq!(store.slot_ids(), vec![slot_pwd_b]);
    assert_eq!(rng.log(), REMOVE_DRAWS);
    let _ = open_phone(world, slot_pwd_b, Some(pwd_b));
}

#[test]
fn phone_create_add_remove_replace_and_all_rekey_reasons() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let pwd_a = Password::from_bytes(b"phone-pass-aaa").unwrap();
    let pwd_b = Password::from_bytes(b"phone-pass-bbb").unwrap();
    let (mut store, slot_pin) = create_pin_store(&world, &mut rng);
    assert_eq!((store.generation(), store.state_gen()), (1, 1));
    assert_eq!(rng.log(), CREATE_DRAWS);
    let bind_g1 = store.binding_id();

    let slot_fp_pwd = add_fp_pwd_slot(&world, &mut store, &mut rng, slot_pin, &pwd_a);
    assert_eq!((store.generation(), store.state_gen()), (2, 1));
    assert_eq!(store.binding_id(), bind_g1);
    let _ = open_phone(&world.snapshot(), slot_fp_pwd, Some(&pwd_a));

    check_monthly_rekey(&world, &mut store, &mut rng);
    check_other_rekeys(&world, &mut store, &mut rng, slot_pin, slot_fp_pwd, &pwd_a);
    let slot_pwd_b =
        check_replace_slot(&world, &mut store, &mut rng, slot_pin, slot_fp_pwd, &pwd_b);
    check_remove_slot(&world, &mut store, &mut rng, slot_pin, slot_pwd_b, &pwd_b);
}

#[test]
fn colliding_binding_id_fails_closed_without_overwriting_live_binding_key() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let (mut store, slot) = create_pin_store(&world, &mut rng);
    let live_bind = store.binding_id();
    rng.queue(Draw::BindingId, live_bind.as_bytes().to_vec());
    let err = world
        .with_env(false, |env| store.rekey(env, &mut rng, Rekey::Monthly))
        .unwrap_err();
    assert_eq!(
        err,
        super::ChangeError::NotCommitted(super::ChangeCause::BindingIdCollision)
    );
    let _ = open_phone(&world, slot, None);
}
