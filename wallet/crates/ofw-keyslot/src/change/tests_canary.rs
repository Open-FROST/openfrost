//! Design 24's canary tests run enrollment, unlock, re-key and cleanup with known secrets on both
//! phone and desktop (with a version floor) and assert that no outward byte passed to `Root`,
//! `Keystore` or `VersionFloor` holds any secret, its SHA-256, or the lowercase or uppercase hex
//! encoding of those bytes. The state key crosses `States` by design so the state sealer can read and write sealed
//! state, so these tests leave `States` arguments out while still checking that the state key
//! never leaks across the other traits. HPKE's shared secrets and context keys stay inside `hpke`
//! and cannot be recomputed here without writing HPKE ourselves, so those internal intermediates
//! are outside this boundary canary.

mod keychain;

use hmac::{Hmac, Mac};
use hpke::kem::{DhP256HkdfSha256, Kem};
use hpke::Serializable;
use ofw_codec::hex;
use sha2::{Digest, Sha256};

use super::tests::open_phone;
use super::{NewFactor, NewSlot, Rekey};
use crate::derive::{
    bind_message, derive_slot_keypair, derive_slot_set_key, factor_message, slot_seed,
    slot_transcript,
};
use crate::entropy::Draw;
use crate::fakes::{FakeWorld, ScriptedEntropy};
use crate::format::{FactorEntry, FactorKind, FactorParams, Platform, SlotRecord, SLOT_SET_R_LEN};
use crate::keys::{FactorOutput, SlotId};
use crate::open::{Inputs, MissingFloor};
use crate::password::{derive_password_output, Password};
use crate::platform::{binding_alias, factor_alias};
use crate::store::{start, Start, Store};

fn fake_answer(world: &FakeWorld, alias: &str, message: &[u8]) -> Vec<u8> {
    let key = world.0.borrow().keystore[alias].0;
    let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(&key).expect("HMAC key");
    mac.update(message);
    mac.finalize().into_bytes().to_vec()
}

fn entry_output(
    world: &FakeWorld,
    store: &Store,
    slot_id: SlotId,
    entry: &FactorEntry,
    pwd: &Password,
) -> FactorOutput {
    match (entry.kind, &entry.params) {
        (FactorKind::Password, FactorParams::Password(params)) => {
            derive_password_output(pwd, entry.salt, *params).expect("password output")
        }
        (kind, _) => {
            let m = factor_message(store.store_id(), slot_id, kind, entry.salt);
            let alias = factor_alias(slot_id, kind, entry.salt);
            let mut output = FactorOutput::zeroed();
            output
                .as_mut_bytes()
                .copy_from_slice(&fake_answer(world, &alias, &m));
            output
        }
    }
}

fn one_slot_secrets(
    world: &FakeWorld,
    store: &Store,
    record: &SlotRecord,
    pwd: &Password,
    out: &mut Vec<Vec<u8>>,
) {
    let header = store.keyring().header();
    let mut outputs = Vec::new();
    for entry in &record.entries {
        let output = entry_output(world, store, record.id, entry, pwd);
        out.push(output.bytes().to_vec());
        outputs.push(output);
    }
    if header.platform == Platform::Phone {
        let m_bind = bind_message(header.store_id, header.binding_id, record.id);
        let alias = binding_alias(header.binding_id);
        out.push(fake_answer(world, &alias, &m_bind));
    }
    let transcript = slot_transcript(&header.static_bytes(), &record.description());
    let seed = slot_seed(&transcript, &outputs);
    out.push(seed.bytes().to_vec());
    out.push(derive_slot_keypair(&seed).sk.to_bytes().to_vec());
}

fn collect_store_secrets(
    world: &FakeWorld,
    store: &Store,
    pwds: &[(SlotId, &Password)],
    fallback_pwd: &Password,
    out: &mut Vec<Vec<u8>>,
) {
    out.push(store.master_key().bytes().to_vec());
    out.push(
        store
            .current_state_key()
            .expect("unlocked")
            .as_bytes()
            .to_vec(),
    );
    out.push(store.slot_set().sender_sk.bytes().to_vec());
    let r: [u8; SLOT_SET_R_LEN] = store.keyring().sealed_slot_set()[..SLOT_SET_R_LEN]
        .try_into()
        .expect("slot-set r");
    let set_key = derive_slot_set_key(&r, store.store_id(), store.master_key());
    out.push(set_key.bytes().to_vec());
    for entry in &store.slot_set().slots {
        out.push(entry.recipient_pk.bytes().to_vec());
    }
    for record in store.keyring().slots() {
        let pwd = pwds
            .iter()
            .find(|(id, _)| *id == record.id)
            .map(|(_, p)| *p)
            .unwrap_or(fallback_pwd);
        one_slot_secrets(world, store, record, pwd, out);
    }
}

fn collect_entropy_secrets(rng: &ScriptedEntropy, out: &mut Vec<Vec<u8>>) {
    for (draw, bytes) in rng.drawn() {
        match draw {
            Draw::SenderKey => out.push(bytes.clone()),
            Draw::WrapEphemeral => {
                out.push(bytes.clone());
                let (eph_sk, _) = DhP256HkdfSha256::derive_keypair(bytes);
                out.push(eph_sk.to_bytes().to_vec());
            }
            _ => {}
        }
    }
}

fn expand_needles(secrets: &[Vec<u8>]) -> Vec<Vec<u8>> {
    let mut needles = Vec::with_capacity(secrets.len() * 6);
    for secret in secrets {
        let hash = Sha256::digest(secret).to_vec();
        for raw in [secret.as_slice(), hash.as_slice()] {
            let lower = hex::encode(raw);
            let upper = lower.to_ascii_uppercase();
            needles.push(raw.to_vec());
            needles.push(lower.into_bytes());
            needles.push(upper.into_bytes());
        }
    }
    needles
}

fn assert_no_secret_leaked(world: &FakeWorld, secrets: &[Vec<u8>]) {
    let needles = expand_needles(secrets);
    let outward = world.0.borrow().outward.clone();
    assert!(!outward.is_empty());
    for record in &outward {
        for needle in &needles {
            let found = record.windows(needle.len()).any(|w| w == needle.as_slice());
            assert!(!found, "a secret reached the platform layer");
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
    let mut secrets = vec![pwd.as_bytes().to_vec()];
    collect_store_secrets(&world, &store, &[(slot, &pwd)], &pwd, &mut secrets);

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
    collect_store_secrets(&world, &store, &[(slot, &pwd)], &pwd, &mut secrets);
    world
        .with_env(false, |env| store.rekey(env, &mut rng, Rekey::Monthly))
        .expect("re-key");
    let (reopened, _) = open_phone(&world, slot, Some(&pwd));
    collect_store_secrets(&world, &reopened, &[(slot, &pwd)], &pwd, &mut secrets);
    collect_entropy_secrets(&rng, &mut secrets);
    assert_no_secret_leaked(&world, &secrets);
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
    secrets: &mut Vec<Vec<u8>>,
) -> (Store, SlotId, SlotId) {
    let (f1, f2) = (pwd_spec(pwd1), pwd_spec(pwd2));
    let mut store = world
        .with_env(true, |e| {
            Store::create(e, rng, Platform::Desktop, &NewSlot { factors: &f1 })
        })
        .expect("create desktop");
    let s1 = store.slot_ids()[0];
    collect_store_secrets(world, &store, &[(s1, pwd1)], pwd1, secrets);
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
    collect_store_secrets(world, &store, &[(s1, pwd1), (s2, pwd2)], pwd1, secrets);
    (store, s1, s2)
}

#[test]
fn no_secret_or_its_hash_reaches_the_desktop_platform_layer_with_floor() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let pwd1 = Password::from_bytes(b"desktop canary 1").unwrap();
    let pwd2 = Password::from_bytes(b"desktop canary 2").unwrap();
    let mut secrets = vec![pwd1.as_bytes().to_vec(), pwd2.as_bytes().to_vec()];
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
        &pwd1,
        &mut secrets,
    );
    collect_entropy_secrets(&rng, &mut secrets);
    assert_no_secret_leaked(&world, &secrets);
}
