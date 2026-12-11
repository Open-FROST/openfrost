//! An entropy failure at every draw of a desktop create or change leaves no leftovers and keeps
//! the floor, with and without a floor backend.

use super::{ChangeCause, ChangeError, NewFactor, NewSlot, Rekey};
use crate::entropy::EntropyError;
use crate::fakes::{FakeWorld, ScriptedEntropy};
use crate::format::Platform;
use crate::keys::{SlotId, StoreId};
use crate::open::{Inputs, MissingFloor};
use crate::password::Password;
use crate::platform::Env;
use crate::store::{Fresh, Store};

const ENTROPY_FAILED: ChangeError = ChangeError::NotCommitted(ChangeCause::Entropy(EntropyError));
const FIRST: &[u8] = b"desk-entropy-01";
const SECOND: &[u8] = b"desk-entropy-02";
const THIRD: &[u8] = b"desk-entropy-03";

/// The durable keyring, the temp file, the state directories and the floor records.
type Snapshot = (
    Option<Vec<u8>>,
    Option<Vec<u8>>,
    Vec<String>,
    Vec<(StoreId, u64)>,
);

/// A desktop change under test. It gets the second slot's id and runs with the given entropy.
type DeskOp =
    fn(&mut Store, &mut Env<'_>, &mut ScriptedEntropy, Fresh, SlotId) -> Result<(), ChangeError>;

fn snapshot(world: &FakeWorld) -> Snapshot {
    let inner = world.0.borrow();
    (
        inner.durable_keyring.clone(),
        inner.volatile_temp.clone(),
        inner.states.keys().cloned().collect(),
        inner
            .floor
            .iter()
            .map(|(id, gen_num)| (*id, *gen_num))
            .collect(),
    )
}

fn pwd(bytes: &[u8]) -> Password {
    Password::from_bytes(bytes).expect("valid password")
}

fn create_desk(
    world: &FakeWorld,
    rng: &mut ScriptedEntropy,
    with_floor: bool,
) -> Result<Store, ChangeError> {
    let first = pwd(FIRST);
    let factors = [NewFactor::Password {
        typed: &first,
        retyped: &first,
    }];
    let spec = NewSlot { factors: &factors };
    world.with_env(with_floor, |e| {
        Store::create(e, rng, Platform::Desktop, &spec)
    })
}

fn add_pwd_slot(
    store: &mut Store,
    env: &mut Env<'_>,
    rng: &mut ScriptedEntropy,
    fresh: Fresh,
    bytes: &[u8],
) -> Result<SlotId, ChangeError> {
    let new = pwd(bytes);
    let factors = [NewFactor::Password {
        typed: &new,
        retyped: &new,
    }];
    store.add(env, rng, fresh, &NewSlot { factors: &factors })
}

/// Re-opens the first password's slot `s1` for a change.
fn reauth_first(world: &FakeWorld, store: &mut Store, s1: SlotId, with_floor: bool) -> Fresh {
    let first = pwd(FIRST);
    let inputs = Inputs {
        password: Some(&first),
    };
    world
        .with_env(with_floor, |e| store.reauthenticate(e, s1, &inputs))
        .expect("desktop reauthenticate")
}

/// Creates a desktop store with two password slots and returns it with both slots' ids.
fn two_slot_desk(with_floor: bool) -> (FakeWorld, Store, SlotId, SlotId) {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let mut store = create_desk(&world, &mut rng, with_floor).expect("create");
    let s1 = store.slot_ids()[0];
    let fresh = reauth_first(&world, &mut store, s1, with_floor);
    let s2 = world
        .with_env(with_floor, |e| {
            add_pwd_slot(&mut store, e, &mut rng, fresh, SECOND)
        })
        .expect("add second slot");
    (world, store, s1, s2)
}

/// Runs `op` once on a copy of `world` and returns how many draws it made.
fn probe_draws(
    world: &FakeWorld,
    store: &Store,
    (s1, s2): (SlotId, SlotId),
    op: DeskOp,
    with_floor: bool,
) -> usize {
    let probe = world.snapshot();
    let first = pwd(FIRST);
    let inputs = Inputs {
        password: Some(&first),
    };
    let (mut copy, fresh) = probe
        .with_env(with_floor, |e| {
            Store::open(e, store.keyring(), s1, &inputs, MissingFloor::Refuse)
        })
        .expect("probe open");
    let mut rng = ScriptedEntropy::new();
    probe
        .with_env(with_floor, |e| op(&mut copy, e, &mut rng, fresh, s2))
        .expect("probe change");
    rng.log().len()
}

/// Fails `op` at each of its draws on a two-slot desktop store, and checks that each failure
/// keeps the disk, the floor and the session as they were.
fn sweep_desktop_change(op: DeskOp) {
    for with_floor in [true, false] {
        let (world, mut store, s1, s2) = two_slot_desk(with_floor);
        let draws = probe_draws(&world, &store, (s1, s2), op, with_floor);
        assert!(draws >= 3, "every desktop change draws a key, a wrap and r");
        let before = snapshot(&world);
        for draw in 0..draws {
            let fresh = reauth_first(&world, &mut store, s1, with_floor);
            let mut failing = ScriptedEntropy::new();
            failing.fail_at(draw);
            let res = world.with_env(with_floor, |e| op(&mut store, e, &mut failing, fresh, s2));
            let at = format!("draw {draw}, floor {with_floor}");
            assert_eq!(res, Err(ENTROPY_FAILED), "{at}");
            assert_eq!(snapshot(&world), before, "{at}");
            assert!(!store.is_locked(), "{at}");
        }
    }
}

#[test]
fn entropy_failure_at_every_draw_of_a_desktop_create_leaves_no_leftovers() {
    for with_floor in [true, false] {
        let mut probe_rng = ScriptedEntropy::new();
        create_desk(&FakeWorld::new(), &mut probe_rng, with_floor).expect("probe create");
        assert!(
            probe_rng.log().len() >= 6,
            "create draws ids, keys, a salt, a wrap and r"
        );
        for draw in 0..probe_rng.log().len() {
            let world = FakeWorld::new();
            let mut rng = ScriptedEntropy::new();
            rng.fail_at(draw);
            let err = create_desk(&world, &mut rng, with_floor).unwrap_err();
            assert_eq!(err, ENTROPY_FAILED, "draw {draw}, floor {with_floor}");
            assert_eq!(snapshot(&world), (None, None, vec![], vec![]));
        }
    }
}

#[test]
fn entropy_failure_at_every_draw_of_a_desktop_add_leaves_no_leftovers() {
    sweep_desktop_change(|store, env, rng, fresh, _| {
        add_pwd_slot(store, env, rng, fresh, THIRD).map(|_| ())
    });
}

#[test]
fn entropy_failure_at_every_draw_of_a_desktop_remove_leaves_no_leftovers() {
    sweep_desktop_change(|store, env, rng, fresh, s2| {
        let s1 = store
            .slot_ids()
            .into_iter()
            .find(|id| *id != s2)
            .expect("s1");
        store.remove(env, rng, fresh, s2, &[s1])
    });
}

#[test]
fn entropy_failure_at_every_draw_of_a_desktop_replace_leaves_no_leftovers() {
    sweep_desktop_change(|store, env, rng, fresh, s2| {
        let third = pwd(THIRD);
        let factors = [NewFactor::Password {
            typed: &third,
            retyped: &third,
        }];
        store
            .replace(env, rng, fresh, s2, &NewSlot { factors: &factors })
            .map(|_| ())
    });
}

#[test]
fn entropy_failure_at_every_draw_of_a_desktop_rekey_leaves_no_leftovers() {
    sweep_desktop_change(|store, env, rng, _, _| store.rekey(env, rng, Rekey::Monthly));
}
