use sha2::{Digest, Sha256};

use crate::change::{ChangeError, NewFactor, NewSlot, Rekey};
use crate::fakes::{FakeWorld, ScriptedEntropy};
use crate::format::{FactorKind, Keyring, Platform};
use crate::keys::{SlotId, StateKey};
use crate::open::{Inputs, MissingFloor};
use crate::platform::{
    binding_alias, factor_alias, state_dir_name, KeyRole, BIND_ALIAS_PREFIX, FACTOR_ALIAS_PREFIX,
};
use crate::store::{Fresh, Store};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum OpKind {
    Create,
    Add,
    Remove,
    Replace,
    Rekey,
}

pub(super) struct BaseFixture {
    pub(super) world: FakeWorld,
    pub(super) rng: ScriptedEntropy,
    pub(super) keyring: Keyring,
    pub(super) slot1: SlotId,
    pub(super) slot2: SlotId,
    pub(super) state_key_id: [u8; 32],
}

pub(super) struct OpSnap {
    pub(super) world: FakeWorld,
    pub(super) old_gen: u64,
    pub(super) old_state_gen: u64,
    pub(super) old_key_id: [u8; 32],
    pub(super) removed_slot: Option<SlotId>,
    pub(super) calls: Vec<&'static str>,
}

pub(super) fn key_hash(key: &StateKey) -> [u8; 32] {
    Sha256::digest(key.as_bytes()).into()
}

pub(super) fn open_slot(world: &FakeWorld, kr: &Keyring, slot: SlotId) -> (Store, Fresh) {
    world
        .with_env(false, |env| {
            Store::open(
                env,
                kr,
                slot,
                &Inputs { password: None },
                MissingFloor::Refuse,
            )
        })
        .expect("open slot")
}

fn add_phone_fp(
    world: &FakeWorld,
    store: &mut Store,
    rng: &mut ScriptedEntropy,
    s1: SlotId,
) -> SlotId {
    let fresh = world
        .with_env(false, |e| store.reauthenticate(e, s1, &Inputs::default()))
        .expect("reauth");
    let fp = NewSlot {
        factors: &[NewFactor::Fingerprint],
    };
    world
        .with_env(false, |e| store.add(e, rng, fresh, &fp))
        .expect("add")
}

pub(super) fn build_base_fixture() -> BaseFixture {
    let world = FakeWorld::new();
    world.insert_alias("openfrost.entropy", KeyRole::Binding);
    world.insert_alias("openfrost.probe", KeyRole::Binding);
    let mut rng = ScriptedEntropy::new();
    let pin = NewSlot {
        factors: &[NewFactor::PhonePin],
    };
    let mut store = world
        .with_env(false, |e| Store::create(e, &mut rng, Platform::Phone, &pin))
        .expect("create");
    let slot1 = store.slot_ids()[0];
    let slot2 = add_phone_fp(&world, &mut store, &mut rng, slot1);
    BaseFixture {
        keyring: store.keyring().clone(),
        state_key_id: key_hash(&store.current_state_key().expect("unlocked")),
        world,
        rng,
        slot1,
        slot2,
    }
}

fn dispatch_op(
    world: &FakeWorld,
    store: &mut Store,
    rng: &mut ScriptedEntropy,
    fresh: Fresh,
    base: &BaseFixture,
    op: OpKind,
) -> Result<(), ChangeError> {
    let both = NewSlot {
        factors: &[NewFactor::PhonePin, NewFactor::Fingerprint],
    };
    world.with_env(false, |env| match op {
        OpKind::Add => store.add(env, rng, fresh, &both).map(|_| ()),
        OpKind::Remove => store.remove(env, rng, fresh, base.slot2, &[base.slot1, base.slot2]),
        OpKind::Replace => store
            .replace(env, rng, fresh, base.slot2, &both)
            .map(|_| ()),
        OpKind::Rekey => store.rekey(env, rng, Rekey::Requested(fresh)),
        OpKind::Create => unreachable!(),
    })
}

pub(super) fn run_op(
    base: &BaseFixture,
    op: OpKind,
    crash_at: Option<usize>,
) -> (OpSnap, Result<(), ChangeError>) {
    if op == OpKind::Create {
        return run_create(crash_at);
    }
    let world = base.world.snapshot();
    let mut rng = base.rng.clone();
    let (mut store, fresh) = open_slot(&world, &base.keyring, base.slot1);
    world.clear_calls();
    world.set_crash_at(crash_at);
    let res = dispatch_op(&world, &mut store, &mut rng, fresh, base, op);
    let snap = OpSnap {
        calls: world.calls(),
        world,
        old_gen: base.keyring.header().generation,
        old_state_gen: base.keyring.header().state_gen,
        old_key_id: base.state_key_id,
        removed_slot: matches!(op, OpKind::Remove | OpKind::Replace).then_some(base.slot2),
    };
    (snap, res)
}

fn run_create(crash_at: Option<usize>) -> (OpSnap, Result<(), ChangeError>) {
    let world = FakeWorld::new();
    world.insert_alias("openfrost.entropy", KeyRole::Binding);
    world.insert_alias("openfrost.probe", KeyRole::Binding);
    let mut rng = ScriptedEntropy::new();
    let pin = NewSlot {
        factors: &[NewFactor::PhonePin],
    };
    world.clear_calls();
    world.set_crash_at(crash_at);
    let res = world
        .with_env(false, |env| {
            Store::create(env, &mut rng, Platform::Phone, &pin)
        })
        .map(|_| ());
    let snap = OpSnap {
        calls: world.calls(),
        world,
        old_gen: 0,
        old_state_gen: 0,
        old_key_id: [0; 32],
        removed_slot: None,
    };
    (snap, res)
}

fn expected_ks_aliases(store: &Store) -> Vec<String> {
    let mut out: Vec<String> = store
        .keyring()
        .slots()
        .iter()
        .flat_map(|s| {
            s.entries
                .iter()
                .filter(|e| matches!(e.kind, FactorKind::PhonePin | FactorKind::Fingerprint))
                .map(move |e| factor_alias(s.id, e.kind, e.salt))
        })
        .collect();
    out.sort();
    out
}

pub(super) fn assert_clean_phone_world(world: &FakeWorld, store: &Store) {
    let inner = world.0.borrow();
    assert_eq!(inner.states.len(), 1);
    let rec = inner
        .states
        .get(&state_dir_name(store.state_gen()))
        .expect("live state dir");
    assert!(!rec.mixed_keys);
    assert_eq!(
        rec.key_id,
        key_hash(&store.current_state_key().expect("unlocked"))
    );
    let live_bind = binding_alias(store.binding_id());
    let binds: Vec<_> = inner
        .keystore
        .keys()
        .filter(|a| a.starts_with(BIND_ALIAS_PREFIX))
        .collect();
    assert_eq!(binds, vec![&live_bind]);
    let actual_ks: Vec<String> = inner
        .keystore
        .keys()
        .filter(|a| a.starts_with(FACTOR_ALIAS_PREFIX))
        .cloned()
        .collect();
    assert_eq!(actual_ks, expected_ks_aliases(store));
    assert!(inner.keystore.contains_key("openfrost.entropy"));
    assert!(inner.keystore.contains_key("openfrost.probe"));
}

pub(super) fn assert_empty_root(world: &FakeWorld) {
    let inner = world.0.borrow();
    assert!(inner.states.is_empty());
    assert!(inner.volatile_temp.is_none());
    assert!(!inner
        .keystore
        .keys()
        .any(|a| a.starts_with(BIND_ALIAS_PREFIX)));
    assert!(!inner
        .keystore
        .keys()
        .any(|a| a.starts_with(FACTOR_ALIAS_PREFIX)));
    assert!(inner.keystore.contains_key("openfrost.entropy"));
    assert!(inner.keystore.contains_key("openfrost.probe"));
}
