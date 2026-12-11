//! Shared desktop fixture helpers for crash and fault sweeps.

use crate::change::{ChangeError, NewFactor, NewSlot, Rekey};
use crate::fakes::{FakeWorld, ScriptedEntropy};
use crate::format::{Keyring, Platform};
use crate::keys::SlotId;
use crate::open::{Inputs, MissingFloor};
use crate::password::Password;
use crate::store::{Fresh, Store};

use super::tests_crash_helpers::{key_hash, OpKind};

pub(super) struct DeskBase {
    pub(super) world: FakeWorld,
    pub(super) rng: ScriptedEntropy,
    pub(super) keyring: Keyring,
    pub(super) slot1: SlotId,
    pub(super) slot2: SlotId,
    pub(super) pwd1: Password,
    pub(super) pwd3: Password,
    pub(super) state_key_id: [u8; 32],
}

pub(super) struct DeskSnap {
    pub(super) world: FakeWorld,
    pub(super) old_gen: u64,
    pub(super) old_state_gen: u64,
    pub(super) old_key_id: [u8; 32],
    pub(super) old_keyring: Option<Keyring>,
    pub(super) removed_slot: Option<SlotId>,
    pub(super) slot_pwds: Vec<(SlotId, Password)>,
    pub(super) calls: Vec<&'static str>,
}

pub(super) fn pwd_bytes(label: &[u8]) -> Password {
    Password::from_bytes(label).expect("valid password")
}

pub(super) fn pwd_factor(pwd: &Password) -> [NewFactor<'_>; 1] {
    [NewFactor::Password {
        typed: pwd,
        retyped: pwd,
    }]
}

pub(super) fn open_desk_slot(
    world: &FakeWorld,
    kr: &Keyring,
    slot: SlotId,
    pwd: &Password,
    missing: MissingFloor,
) -> (Store, Fresh) {
    let inputs = Inputs {
        password: Some(pwd),
    };
    world
        .with_env(true, |env| Store::open(env, kr, slot, &inputs, missing))
        .expect("desktop slot opens")
}

fn create_desk_store(world: &FakeWorld, rng: &mut ScriptedEntropy, pwd: &Password) -> Store {
    let f1 = pwd_factor(pwd);
    world
        .with_env(true, |e| {
            Store::create(e, rng, Platform::Desktop, &NewSlot { factors: &f1 })
        })
        .expect("create desktop")
}

fn add_desk_pwd(
    world: &FakeWorld,
    store: &mut Store,
    rng: &mut ScriptedEntropy,
    slot1: SlotId,
    pwd1: &Password,
    pwd2: &Password,
) -> SlotId {
    let in1 = Inputs {
        password: Some(pwd1),
    };
    let f = world
        .with_env(true, |e| store.reauthenticate(e, slot1, &in1))
        .expect("reauth desktop slot1");
    let f2 = pwd_factor(pwd2);
    let spec2 = NewSlot { factors: &f2 };
    world
        .with_env(true, |e| store.add(e, rng, f, &spec2))
        .unwrap()
}

pub(super) fn build_desk_base() -> DeskBase {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let (pwd1, pwd2, pwd3) = (
        pwd_bytes(b"desk-slot-one-1"),
        pwd_bytes(b"desk-slot-two-2"),
        pwd_bytes(b"desk-slot-three"),
    );
    let mut store = create_desk_store(&world, &mut rng, &pwd1);
    let slot1 = store.slot_ids()[0];
    let slot2 = add_desk_pwd(&world, &mut store, &mut rng, slot1, &pwd1, &pwd2);
    DeskBase {
        keyring: store.keyring().clone(),
        state_key_id: key_hash(&store.current_state_key().expect("unlocked")),
        world,
        rng,
        slot1,
        slot2,
        pwd1,
        pwd3,
    }
}

fn run_desk_create(crash_at: Option<usize>) -> (DeskSnap, Result<(), ChangeError>) {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let pwd1 = pwd_bytes(b"desk-create-pwd");
    let f1 = pwd_factor(&pwd1);
    world.clear_calls();
    world.set_crash_at(crash_at);
    let res = world
        .with_env(true, |e| {
            Store::create(e, &mut rng, Platform::Desktop, &NewSlot { factors: &f1 })
        })
        .map(|_| ());
    let snap = DeskSnap {
        calls: world.calls(),
        world,
        old_gen: 0,
        old_state_gen: 0,
        old_key_id: [0; 32],
        old_keyring: None,
        removed_slot: None,
        slot_pwds: vec![(SlotId::new([0; 16]), pwd1)],
    };
    (snap, res)
}

fn dispatch_desk_op(
    world: &FakeWorld,
    store: &mut Store,
    rng: &mut ScriptedEntropy,
    fresh: Fresh,
    base: &DeskBase,
    op: OpKind,
) -> Result<(), ChangeError> {
    let f3 = pwd_factor(&base.pwd3);
    let spec = NewSlot { factors: &f3 };
    world.with_env(true, |env| match op {
        OpKind::Add => store.add(env, rng, fresh, &spec).map(|_| ()),
        OpKind::Remove => store.remove(env, rng, fresh, base.slot2, &[base.slot1, base.slot2]),
        OpKind::Replace => store
            .replace(env, rng, fresh, base.slot2, &spec)
            .map(|_| ()),
        OpKind::Rekey => store.rekey(env, rng, Rekey::Requested(fresh)),
        OpKind::Create => unreachable!(),
    })
}

fn desk_slot_pwds(base: &DeskBase) -> Vec<(SlotId, Password)> {
    vec![
        (base.slot1, pwd_bytes(b"desk-slot-one-1")),
        (base.slot2, pwd_bytes(b"desk-slot-two-2")),
        (SlotId::new([0; 16]), pwd_bytes(b"desk-slot-three")),
    ]
}

fn build_desk_snap(base: &DeskBase, world: FakeWorld, op: OpKind) -> DeskSnap {
    DeskSnap {
        calls: world.calls(),
        world,
        old_gen: base.keyring.header().generation,
        old_state_gen: base.keyring.header().state_gen,
        old_key_id: base.state_key_id,
        old_keyring: Some(base.keyring.clone()),
        removed_slot: matches!(op, OpKind::Remove | OpKind::Replace).then_some(base.slot2),
        slot_pwds: desk_slot_pwds(base),
    }
}

pub(super) fn run_desk_op(
    base: &DeskBase,
    op: OpKind,
    crash_at: Option<usize>,
) -> (DeskSnap, Result<(), ChangeError>) {
    if op == OpKind::Create {
        return run_desk_create(crash_at);
    }
    let world = base.world.snapshot();
    let mut rng = base.rng.clone();
    let (mut store, fresh) = open_desk_slot(
        &world,
        &base.keyring,
        base.slot1,
        &base.pwd1,
        MissingFloor::Refuse,
    );
    world.clear_calls();
    world.set_crash_at(crash_at);
    let res = dispatch_desk_op(&world, &mut store, &mut rng, fresh, base, op);
    (build_desk_snap(base, world, op), res)
}

pub(super) fn password_for_slot(snap: &DeskSnap, slot: SlotId) -> &Password {
    snap.slot_pwds
        .iter()
        .find(|(id, _)| *id == slot)
        .map(|(_, p)| p)
        .unwrap_or_else(|| &snap.slot_pwds.last().expect("fallback pwd").1)
}
