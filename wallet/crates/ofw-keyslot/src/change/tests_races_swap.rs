//! Rollback and commit-time races when another valid keyring appears with the same state name.

use super::tests::open_phone;
use super::tests_stale::create_phone;
use super::{ChangeError, Rekey};
use crate::entropy::{Draw, Entropy, EntropyError};
use crate::fakes::{FakeWorld, ScriptedEntropy, StateDirRecord, WorldSwap};
use crate::keys::SlotId;
use crate::platform::{binding_alias, state_dir_name, KeyRole};
use crate::store::{Locked, Store};

struct ValidNextGen {
    keyring: Vec<u8>,
    state_name: String,
    state_rec: StateDirRecord,
    bind_alias: String,
    bind_entry: ([u8; 32], KeyRole),
}

impl ValidNextGen {
    fn into_swap(self, at: usize) -> WorldSwap {
        WorldSwap {
            at,
            keyring: Some(Some(self.keyring)),
            state: Some((self.state_name, self.state_rec)),
            keystore_entry: Some((self.bind_alias, self.bind_entry)),
            floor: None,
        }
    }
}

fn build_valid_gen_two(world: &FakeWorld, slot: SlotId) -> ValidNextGen {
    let snap = world.snapshot();
    let mut other_rng = ScriptedEntropy::new();
    other_rng.queue(Draw::MasterKey, vec![0x91; 32]);
    other_rng.queue(Draw::BindingId, vec![0x92; 16]);
    let mut other = open_phone(&snap, slot, None).0;
    snap.with_env(false, |e| other.rekey(e, &mut other_rng, Rekey::Monthly))
        .expect("build gen 2");
    let inner = snap.0.borrow();
    let state_name = state_dir_name(2);
    let bind_alias = binding_alias(other.binding_id());
    ValidNextGen {
        keyring: other.keyring().to_bytes(),
        state_rec: inner.states[&state_name].clone(),
        state_name,
        bind_entry: inner.keystore[&bind_alias],
        bind_alias,
    }
}

fn probe_rekey_calls(world: &FakeWorld, slot: SlotId, rng: &ScriptedEntropy) -> Vec<&'static str> {
    let probe = world.snapshot();
    let mut ps = open_phone(&probe, slot, None).0;
    probe.clear_calls();
    probe
        .with_env(false, |e| ps.rekey(e, &mut rng.clone(), Rekey::Monthly))
        .expect("probe rekey");
    probe.calls()
}

fn assert_gen_two_survived_and_locked(
    world: &FakeWorld,
    store: &Store,
    slot: SlotId,
    want_kr: &[u8],
    want_key_id: [u8; 32],
) {
    assert!(store.is_locked());
    assert_eq!(store.current_state_key().err(), Some(Locked));
    let inner = world.0.borrow();
    assert_eq!(inner.volatile_keyring.as_deref(), Some(want_kr));
    let rec = inner
        .states
        .get(&state_dir_name(2))
        .expect("gen 2 state survives");
    assert_eq!(rec.key_id, want_key_id);
    assert!(!rec.mixed_keys);
    drop(inner);
    let (reopened, _) = open_phone(world, slot, None);
    assert_eq!(reopened.generation(), 2);
}

#[test]
fn commit_read_swap_with_valid_next_gen_keeps_state_and_locks() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let slot = create_phone(&world, &mut rng);
    let (mut store, _) = open_phone(&world, slot, None);
    let gen2 = build_valid_gen_two(&world, slot);
    let (want_kr, want_key) = (gen2.keyring.clone(), gen2.state_rec.key_id);
    let calls = probe_rekey_calls(&world, slot, &rng);
    let commit_read = calls
        .iter()
        .position(|c| *c == "root.write_temp")
        .expect("write_temp")
        - 1;
    assert_eq!(calls[commit_read], "root.read_keyring");

    world.clear_calls();
    world.set_swap_at(Some(gen2.into_swap(commit_read)));
    let err = world
        .with_env(false, |e| store.rekey(e, &mut rng, Rekey::Monthly))
        .unwrap_err();
    assert_eq!(err, ChangeError::StaleStore);
    assert!(!world.calls()[commit_read..].contains(&"root.erase_state"));
    assert!(!world.calls()[commit_read..].contains(&"keystore.delete"));
    assert_gen_two_survived_and_locked(&world, &store, slot, &want_kr, want_key);
}

#[test]
fn commit_read_error_deletes_nothing_locks_and_returns_unreadable() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let slot = create_phone(&world, &mut rng);
    let (mut store, _) = open_phone(&world, slot, None);
    let calls = probe_rekey_calls(&world, slot, &rng);
    let commit_read = calls
        .iter()
        .position(|c| *c == "root.write_temp")
        .expect("write_temp")
        - 1;

    world.clear_calls();
    world.set_fail_once_at(Some(commit_read));
    let err = world
        .with_env(false, |e| store.rekey(e, &mut rng, Rekey::Monthly))
        .unwrap_err();
    world.set_fail_once_at(None);

    assert!(matches!(err, ChangeError::KeyringUnreadable(_)));
    assert!(store.is_locked());
    assert!(!world.calls()[commit_read..].contains(&"root.erase_state"));
    assert!(!world.calls()[commit_read..].contains(&"keystore.delete"));
    assert_eq!(world.0.borrow().states.len(), 2);
}

struct SwapOnDrawEntropy {
    inner: ScriptedEntropy,
    world: FakeWorld,
    swap: Option<WorldSwap>,
    fail_draw: usize,
}

impl Entropy for SwapOnDrawEntropy {
    fn fill(&mut self, draw: Draw, out: &mut [u8]) -> Result<(), EntropyError> {
        if self.inner.log().len() == self.fail_draw {
            if let Some(swap) = self.swap.take() {
                self.world.0.borrow_mut().apply_swap(swap);
            }
            return Err(EntropyError);
        }
        self.inner.fill(draw, out)
    }
}

#[test]
fn swap_before_failing_entropy_draw_keeps_next_gen_state_and_locks() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let slot = create_phone(&world, &mut rng);
    let (mut store, _) = open_phone(&world, slot, None);
    let gen2 = build_valid_gen_two(&world, slot);
    let (want_kr, want_key) = (gen2.keyring.clone(), gen2.state_rec.key_id);
    rng.clear_log();
    // Draws during rekey: 0 MasterKey, 1 BindingId, then states.write, then 2 WrapEphemeral.
    let mut swap_rng = SwapOnDrawEntropy {
        inner: rng,
        world: world.clone(),
        swap: Some(gen2.into_swap(0)),
        fail_draw: 2,
    };

    let err = world
        .with_env(false, |e| store.rekey(e, &mut swap_rng, Rekey::Monthly))
        .unwrap_err();
    assert_eq!(err, ChangeError::StaleStore);
    assert_gen_two_survived_and_locked(&world, &store, slot, &want_kr, want_key);
}

#[test]
fn swap_before_failing_states_check_keeps_next_gen_state_and_locks() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let slot = create_phone(&world, &mut rng);
    let (mut store, _) = open_phone(&world, slot, None);
    let gen2 = build_valid_gen_two(&world, slot);
    let (want_kr, want_key) = (gen2.keyring.clone(), gen2.state_rec.key_id);
    let calls = probe_rekey_calls(&world, slot, &rng);
    let check_idx = calls
        .iter()
        .position(|c| *c == "states.check")
        .expect("states.check");

    world.clear_calls();
    world.set_swap_at(Some(gen2.into_swap(check_idx)));
    let err = world
        .with_env(false, |e| store.rekey(e, &mut rng, Rekey::Monthly))
        .unwrap_err();
    assert_eq!(err, ChangeError::StaleStore);
    assert!(!world.calls()[check_idx..].contains(&"root.erase_state"));
    assert!(!world.calls()[check_idx..].contains(&"keystore.delete"));
    assert_gen_two_survived_and_locked(&world, &store, slot, &want_kr, want_key);
}

fn create_desktop_gen_one() -> (FakeWorld, ScriptedEntropy, Store) {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let pwd = crate::Password::from_bytes(b"floor-commit-pw1").unwrap();
    let factors = [super::NewFactor::Password {
        typed: &pwd,
        retyped: &pwd,
    }];
    let spec = super::NewSlot { factors: &factors };
    let store = world
        .with_env(true, |e| {
            Store::create(e, &mut rng, crate::Platform::Desktop, &spec)
        })
        .expect("create desktop");
    (world, rng, store)
}

fn probe_desktop_commit_floor(world: &FakeWorld, store: &Store, rng: &ScriptedEntropy) -> usize {
    let probe = world.snapshot();
    let mut mk = crate::MasterKey::alloc_zeroed();
    mk.bytes_mut().copy_from_slice(store.master_key().bytes());
    let mut ps = Store::from_opened(
        store.keyring().clone(),
        crate::slot_set::open_slot_set(store.keyring(), store.master_key(), None).unwrap(),
        mk,
        store.binding_key(),
    );
    ps.set_session(store.session_id());
    probe.clear_calls();
    probe
        .with_env(true, |e| ps.rekey(e, &mut rng.clone(), Rekey::Monthly))
        .expect("probe desktop rekey");
    let commit_floor = probe
        .calls()
        .iter()
        .position(|c| *c == "root.write_temp")
        .expect("write_temp")
        - 2;
    assert_eq!(probe.calls()[commit_floor], "floor.read");
    commit_floor
}

#[test]
fn desktop_floor_rise_before_commit_keeps_staged_state_and_locks() {
    let (world, mut rng, mut store) = create_desktop_gen_one();
    let commit_floor = probe_desktop_commit_floor(&world, &store, &rng);

    world.clear_calls();
    world.set_swap_at(Some(WorldSwap {
        at: commit_floor,
        floor: Some((store.store_id(), 2)),
        ..Default::default()
    }));
    let err = world
        .with_env(true, |e| store.rekey(e, &mut rng, Rekey::Monthly))
        .unwrap_err();
    assert_eq!(err, ChangeError::BelowFloor);
    assert!(store.is_locked());
    assert!(!world.calls()[commit_floor..].contains(&"root.erase_state"));
    assert!(world.0.borrow().states.contains_key(&state_dir_name(2)));
    assert!(world.0.borrow().states.contains_key(&state_dir_name(1)));
}

#[test]
fn desktop_floor_rise_before_leftover_erase_deletes_nothing_and_locks() {
    let (world, mut rng, mut store) = create_desktop_gen_one();
    let gen2_state = state_dir_name(2);
    world.insert_dummy_state(&gen2_state);
    let want_key = world.0.borrow().states[&gen2_state].key_id;
    // Call 0 is entry floor.read, call 1 is entry root.read_keyring, call 2 enters write_rekey_state.
    world.clear_calls();
    world.set_swap_at(Some(WorldSwap {
        at: 2,
        floor: Some((store.store_id(), 2)),
        ..Default::default()
    }));
    let err = world
        .with_env(true, |e| store.rekey(e, &mut rng, Rekey::Monthly))
        .unwrap_err();
    assert_eq!(err, ChangeError::BelowFloor);
    assert!(store.is_locked());
    assert!(!world.calls().contains(&"root.erase_state"));
    assert_eq!(world.0.borrow().states[&gen2_state].key_id, want_key);
}
