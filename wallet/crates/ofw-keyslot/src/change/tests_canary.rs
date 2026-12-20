//! Design 24's canary tests run enrollment, unlock, re-key and cleanup with known secrets on both
//! phone and desktop (with a version floor) and assert that no outward byte passed to `Root`,
//! `Keystore` or `VersionFloor` holds any secret, its SHA-256, or the lowercase or uppercase hex
//! encoding of those bytes. The state key crosses `States` by design so the state sealer can read and write sealed
//! state, so these tests leave `States` arguments out while still checking that the state key
//! never leaks across the other traits. HPKE's shared secrets and context keys stay inside `hpke`
//! and cannot be recomputed here without writing HPKE ourselves, so those internal intermediates
//! are outside this boundary canary.

mod keychain;
mod needles;

use needles::assert_no_secret_leaked;

use crate::wipe::Wiped;
use hmac::{Hmac, Mac};
use hpke::kem::{DhP256HkdfSha256, Kem};
use hpke::Serializable;
use ofw_secret::Secret;
use sha2::Sha256;

use super::tests::open_phone;
use super::{NewFactor, NewSlot, Rekey};
use crate::derive::{
    bind_message, derive_slot_keypair, derive_slot_set_key, factor_message, slot_seed,
    slot_transcript,
};
use crate::entropy::Draw;
use crate::fakes::{FakeWorld, ScriptedEntropy};
use crate::format::{FactorEntry, FactorKind, FactorParams, Platform, SlotRecord, SLOT_SET_R_LEN};
use crate::keychain::fake::Items;
use crate::keys::{FactorOutput, SlotId};
use crate::open::{Inputs, MissingFloor};
use crate::password::{derive_password_output, Password};
use crate::platform::{binding_alias, factor_alias};
use crate::store::{start, Start, Store};

fn fake_answer(world: &FakeWorld, alias: &str, message: &[u8]) -> Secret {
    let w = world.0.borrow();
    let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(&w.keystore[alias].0).expect("HMAC key");
    mac.update(message);
    let mut answer = Wiped::new("canary answer");
    Secret::from_bytes(answer.put(mac.finalize().into_bytes()))
}

fn entry_output(
    world: &FakeWorld,
    store: &Store,
    slot_id: SlotId,
    entry: &FactorEntry,
    pwd: Option<&Password>,
    items: Option<&Items>,
) -> FactorOutput {
    match (entry.kind, &entry.params) {
        (FactorKind::Password, FactorParams::Password(params)) => {
            derive_password_output(pwd.unwrap(), entry.salt, *params).expect("password output")
        }
        (FactorKind::Keychain, FactorParams::None) => {
            let names = crate::keychain_names(store.store_id(), slot_id, entry.salt);
            let secret = &items.unwrap().values[names.account()];
            FactorOutput::from_secret(Secret::from_bytes(secret.as_bytes()))
        }
        (kind, _) => {
            let m = factor_message(store.store_id(), slot_id, kind, entry.salt);
            let alias = factor_alias(slot_id, kind, entry.salt);
            let mut output = FactorOutput::zeroed();
            output
                .as_mut_bytes()
                .copy_from_slice(fake_answer(world, &alias, &m).as_bytes());
            output
        }
    }
}

fn one_slot_secrets(
    world: &FakeWorld,
    store: &Store,
    record: &SlotRecord,
    pwd: Option<&Password>,
    items: Option<&Items>,
    out: &mut Vec<Secret>,
) {
    let header = store.keyring().header();
    let mut outputs = Vec::new();
    for entry in &record.entries {
        let output = entry_output(world, store, record.id, entry, pwd, items);
        out.push(Secret::from_bytes(output.bytes()));
        outputs.push(output);
    }
    if header.platform == Platform::Phone {
        let m_bind = bind_message(header.store_id, header.binding_id, record.id);
        let alias = binding_alias(header.binding_id);
        out.push(fake_answer(world, &alias, &m_bind));
    }
    let transcript = slot_transcript(&header.static_bytes(), &record.description());
    let seed = slot_seed(&transcript, &outputs);
    out.push(Secret::from_bytes(seed.bytes()));
    out.push(private_bytes(&derive_slot_keypair(&seed).sk));
}

fn collect_store_secrets(
    world: &FakeWorld,
    store: &Store,
    pwds: &[(SlotId, &Password)],
    items: Option<&Items>,
    out: &mut Vec<Secret>,
) {
    out.push(Secret::from_bytes(store.master_key().bytes()));
    out.push(Secret::from_bytes(
        store.current_state_key().expect("unlocked").as_bytes(),
    ));
    out.push(Secret::from_bytes(store.slot_set().sender_sk.bytes()));
    let r: [u8; SLOT_SET_R_LEN] = store.keyring().sealed_slot_set()[..SLOT_SET_R_LEN]
        .try_into()
        .expect("slot-set r");
    let set_key = derive_slot_set_key(&r, store.store_id(), store.master_key());
    out.push(Secret::from_bytes(set_key.bytes()));
    for entry in &store.slot_set().slots {
        out.push(Secret::from_bytes(entry.recipient_pk.bytes()));
    }
    for record in store.keyring().slots() {
        let pwd = pwds
            .iter()
            .find(|(id, _)| *id == record.id)
            .map(|(_, p)| *p);
        one_slot_secrets(world, store, record, pwd, items, out);
    }
}

fn private_bytes(key: &impl Serializable) -> Secret {
    let mut secret = Secret::zeroed(crate::keys::KEY_LEN);
    key.write_exact(secret.as_mut_bytes());
    secret
}

fn collect_entropy_secrets(rng: &ScriptedEntropy, out: &mut Vec<Secret>) {
    for (draw, bytes) in rng.drawn() {
        match draw {
            Draw::SenderKey | Draw::KeychainSecret => {
                out.push(Secret::from_bytes(bytes.as_bytes()))
            }
            Draw::WrapEphemeral => {
                out.push(Secret::from_bytes(bytes.as_bytes()));
                let (eph_sk, _) = DhP256HkdfSha256::derive_keypair(bytes.as_bytes());
                out.push(private_bytes(&eph_sk));
            }
            _ => {}
        }
    }
}

fn create_phone_canary(world: &FakeWorld, rng: &mut ScriptedEntropy, pwd: &Password) -> Store {
    let factors = [
        NewFactor::PhonePin,
        NewFactor::Password {
            typed: pwd,
            retyped: pwd,
        },
    ];
    let first = NewSlot { factors: &factors };
    world
        .with_env(false, |env| {
            Store::create(env, rng, Platform::Phone, &first)
        })
        .expect("create phone canary")
}

#[test]
fn no_secret_or_its_hash_reaches_the_platform_layer() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let pwd = Password::from_bytes(b"canary password 1").unwrap();
    let mut store = create_phone_canary(&world, &mut rng, &pwd);
    let slot = store.slot_ids()[0];
    let mut secrets = vec![Secret::from_bytes(pwd.as_bytes())];
    collect_store_secrets(&world, &store, &[(slot, &pwd)], None, &mut secrets);

    let inputs = Inputs {
        password: Some(&pwd),
    };
    let fresh = world
        .with_env(false, |env| store.reauthenticate(env, slot, &inputs))
        .expect("reauthenticate");
    let fp = NewSlot {
        factors: &[NewFactor::Fingerprint],
    };
    world
        .with_env(false, |env| store.add(env, &mut rng, fresh, &fp))
        .expect("add");
    collect_store_secrets(&world, &store, &[(slot, &pwd)], None, &mut secrets);
    world
        .with_env(false, |env| store.rekey(env, &mut rng, Rekey::Monthly))
        .expect("re-key");
    let (reopened, _) = open_phone(&world, slot, Some(&pwd));
    collect_store_secrets(&world, &reopened, &[(slot, &pwd)], None, &mut secrets);
    collect_entropy_secrets(&rng, &mut secrets);
    assert_no_secret_leaked(&world, secrets.iter().map(Secret::as_bytes));
}

fn open_desktop_canary(world: &FakeWorld, slot: SlotId, pwd: &Password) -> Store {
    let Start::Keyring(kr) = world
        .with_env(true, |env| start(env, Platform::Desktop))
        .expect("start desktop")
    else {
        panic!("expected desktop keyring");
    };
    let inputs = Inputs {
        password: Some(pwd),
    };
    world
        .with_env(true, |env| {
            Store::open(env, &kr, slot, &inputs, MissingFloor::Refuse)
        })
        .expect("open desktop")
        .0
}

fn pwd_spec(pwd: &Password) -> [NewFactor<'_>; 1] {
    [NewFactor::Password {
        typed: pwd,
        retyped: pwd,
    }]
}

fn create_and_add_desktop_canary(
    world: &FakeWorld,
    rng: &mut ScriptedEntropy,
    pwd1: &Password,
    pwd2: &Password,
    secrets: &mut Vec<Secret>,
) -> (Store, SlotId, SlotId) {
    let (f1, f2) = (pwd_spec(pwd1), pwd_spec(pwd2));
    let mut store = world
        .with_env(true, |e| {
            Store::create(e, rng, Platform::Desktop, &NewSlot { factors: &f1 })
        })
        .expect("create desktop");
    let s1 = store.slot_ids()[0];
    collect_store_secrets(world, &store, &[(s1, pwd1)], None, secrets);
    let inputs = Inputs {
        password: Some(pwd1),
    };
    let fresh = world
        .with_env(true, |e| store.reauthenticate(e, s1, &inputs))
        .expect("reauthenticate");
    let s2 = world
        .with_env(true, |e| {
            store.add(e, rng, fresh, &NewSlot { factors: &f2 })
        })
        .expect("add");
    collect_store_secrets(world, &store, &[(s1, pwd1), (s2, pwd2)], None, secrets);
    (store, s1, s2)
}

#[test]
fn no_secret_or_its_hash_reaches_the_desktop_platform_layer_with_floor() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let pwd1 = Password::from_bytes(b"desktop canary 1").unwrap();
    let pwd2 = Password::from_bytes(b"desktop canary 2").unwrap();
    let mut secrets = vec![
        Secret::from_bytes(pwd1.as_bytes()),
        Secret::from_bytes(pwd2.as_bytes()),
    ];
    let (mut store, s1, s2) =
        create_and_add_desktop_canary(&world, &mut rng, &pwd1, &pwd2, &mut secrets);
    world
        .with_env(true, |e| store.rekey(e, &mut rng, Rekey::Monthly))
        .expect("rekey");
    let reopened = open_desktop_canary(&world, s1, &pwd1);
    assert_eq!(world.0.borrow().floor.get(&reopened.store_id()), Some(&3));
    collect_store_secrets(
        &world,
        &reopened,
        &[(s1, &pwd1), (s2, &pwd2)],
        None,
        &mut secrets,
    );
    collect_entropy_secrets(&rng, &mut secrets);
    assert_no_secret_leaked(&world, secrets.iter().map(Secret::as_bytes));
}
