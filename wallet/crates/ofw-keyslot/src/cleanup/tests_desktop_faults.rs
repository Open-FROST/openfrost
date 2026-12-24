//! Single-call fault sweeps on desktop password stores with a version floor.

use crate::change::{ChangeError, CleanupIssue, NewSlot};
use crate::fakes::FakeWorld;
use crate::open::MissingFloor;
use crate::platform::state_dir_name;
use crate::store::Store;

use super::tests_desktop_helpers::{build_desk_base, open_desk_slot, pwd_factor, DeskBase};

fn baseline_desk_replace_calls(base: &DeskBase) -> Vec<&'static str> {
    let world = base.world.snapshot();
    let mut rng = base.rng.clone();
    let (mut store, fresh) = open_desk_slot(
        &world,
        &base.keyring,
        base.slot1,
        &base.pwd1,
        MissingFloor::Refuse,
    );
    let f3 = pwd_factor(&base.pwd3);
    world.clear_calls();
    world
        .with_env(true, |e| {
            store.replace(e, &mut rng, fresh, base.slot2, &NewSlot { factors: &f3 })
        })
        .expect("baseline desktop replace");
    world.calls()
}

struct DeskFaultCtx {
    calls: Vec<&'static str>,
    states_write_idx: usize,
    replace_idx: usize,
    adopt_idx: usize,
    old_gen: u64,
    old_state: String,
}

fn check_step_seven_fault(
    world: &FakeWorld,
    base: &DeskBase,
    store: &Store,
    err: ChangeError,
    op: &str,
    old_gen: u64,
) {
    assert!(store.is_locked());
    if op == "floor.raise" || op == "floor.read" {
        assert!(matches!(err, ChangeError::Cleanup(CleanupIssue::Floor(_))));
        assert_floor_eq(world, store, old_gen);
    } else if op == "root.read_keyring" {
        assert!(matches!(err, ChangeError::Cleanup(CleanupIssue::Io(_))));
        assert_floor_and_states(world, store, old_gen, 2);
    } else {
        assert!(matches!(err, ChangeError::Cleanup(_)));
        assert_floor_eq(world, store, old_gen + 1);
        let (reopened, _) = open_desk_slot(
            world,
            store.keyring(),
            base.slot1,
            &base.pwd1,
            MissingFloor::Refuse,
        );
        assert_eq!(reopened.cleanup_issue(), None);
        assert_eq!(world.0.borrow().states.len(), 1);
    }
}

fn assert_floor_eq(world: &FakeWorld, store: &Store, want: u64) {
    assert_eq!(world.0.borrow().floor.get(&store.store_id()), Some(&want));
}

fn assert_floor_and_states(world: &FakeWorld, store: &Store, want_floor: u64, want_states: usize) {
    assert_floor_eq(world, store, want_floor);
    assert_eq!(world.0.borrow().states.len(), want_states);
}

fn check_pre_adopt_desk_fault(
    world: &FakeWorld,
    store: &Store,
    err: ChangeError,
    k: usize,
    ctx: &DeskFaultCtx,
    seen: &mut [bool; 4],
) {
    if ctx.calls[k] == "floor.read" {
        assert!(matches!(err, ChangeError::FloorUnreadable(_)) && store.is_locked());
        let want_states = if k > ctx.states_write_idx { 2 } else { 1 };
        assert_floor_and_states(world, store, ctx.old_gen, want_states);
    } else if ctx.calls[k] == "root.read_keyring" {
        assert!(matches!(err, ChangeError::KeyringUnreadable(_)) && store.is_locked());
        let want_states = if k > ctx.states_write_idx { 2 } else { 1 };
        assert_floor_and_states(world, store, ctx.old_gen, want_states);
    } else if k == ctx.replace_idx + 1 {
        assert!(matches!(err, ChangeError::Uncertain(_)) && store.is_locked());
        assert_floor_and_states(world, store, ctx.old_gen, 2);
        seen[1] = true;
    } else {
        assert!(matches!(err, ChangeError::NotCommitted(_)) && !store.is_locked());
        assert_floor_and_states(world, store, ctx.old_gen, 1);
        seen[0] = true;
    }
}

fn check_desk_replace_fault(
    world: &FakeWorld,
    base: &DeskBase,
    store: &Store,
    err: ChangeError,
    k: usize,
    ctx: &DeskFaultCtx,
    seen: &mut [bool; 4],
) {
    if k < ctx.adopt_idx {
        check_pre_adopt_desk_fault(world, store, err, k, ctx, seen);
    } else if k == ctx.adopt_idx {
        assert!(matches!(err, ChangeError::Damaged(_)) && store.is_locked());
        assert!(world.0.borrow().states.contains_key(&ctx.old_state));
        // A failed adoption skips step 7, so both states stay and nothing is erased.
        assert_floor_and_states(world, store, ctx.old_gen, 2);
        assert!(!world.calls()[k..].contains(&"root.erase_state"));
        seen[2] = true;
    } else {
        check_step_seven_fault(world, base, store, err, ctx.calls[k], ctx.old_gen);
        seen[3] = true;
    }
}

fn run_desk_replace_fault(base: &DeskBase, k: usize, ctx: &DeskFaultCtx, seen: &mut [bool; 4]) {
    let world = base.world.snapshot();
    let mut rng = base.rng.clone();
    let (mut store, fresh) = open_desk_slot(
        &world,
        &base.keyring,
        base.slot1,
        &base.pwd1,
        MissingFloor::Refuse,
    );
    let f3 = pwd_factor(&base.pwd3);
    world.clear_calls();
    world.set_fail_once_at(Some(k));
    let err = world
        .with_env(true, |e| {
            store.replace(e, &mut rng, fresh, base.slot2, &NewSlot { factors: &f3 })
        })
        .expect_err("injected desktop fault must fail");
    world.set_fail_once_at(None);
    check_desk_replace_fault(&world, base, &store, err, k, ctx, seen);
}

#[test]
fn desktop_single_fault_at_every_call_of_replace_covers_all_classes() {
    let base = build_desk_base();
    let calls = baseline_desk_replace_calls(&base);
    let call_len = calls.len();
    let states_write_idx = calls.iter().position(|c| *c == "states.write").unwrap();
    let replace_idx = calls
        .iter()
        .position(|c| *c == "root.replace_keyring")
        .unwrap();
    // The change reads keyring at entry, before the leftover erase and before the commit.
    let reads = calls[..replace_idx]
        .iter()
        .filter(|c| **c == "root.read_keyring");
    assert_eq!(reads.count(), 3);
    let ctx = DeskFaultCtx {
        states_write_idx,
        replace_idx,
        adopt_idx: calls.iter().position(|c| *c == "states.adopt").unwrap(),
        calls,
        old_gen: base.keyring.header().generation,
        old_state: state_dir_name(base.keyring.header().state_gen),
    };
    let mut seen = [false; 4];
    for k in 0..call_len {
        run_desk_replace_fault(&base, k, &ctx, &mut seen);
    }
    assert_eq!(seen, [true; 4]);
}

fn open_base(world: &FakeWorld, base: &DeskBase) -> (Store, crate::Fresh) {
    open_desk_slot(
        world,
        &base.keyring,
        base.slot1,
        &base.pwd1,
        MissingFloor::Refuse,
    )
}

fn run_desk_add_fault(base: &DeskBase, calls: &[&str], k: usize, replace_idx: usize) {
    let world = base.world.snapshot();
    let (mut store, fresh) = open_base(&world, base);
    let f3 = pwd_factor(&base.pwd3);
    world.clear_calls();
    world.set_fail_once_at(Some(k));
    let err = world
        .with_env(true, |e| {
            store.add(e, &mut base.rng.clone(), fresh, &NewSlot { factors: &f3 })
        })
        .expect_err("add fault");
    world.set_fail_once_at(None);
    if calls[k] == "root.read_pending" && k > replace_idx {
        assert!(matches!(err, ChangeError::Cleanup(CleanupIssue::Io(_))) && store.is_locked());
        return assert_floor_eq(&world, &store, base.keyring.header().generation + 1);
    }
    assert_floor_eq(&world, &store, base.keyring.header().generation);
    if calls[k] == "floor.read" {
        assert!(matches!(err, ChangeError::FloorUnreadable(_)) && store.is_locked());
    } else if calls[k] == "root.read_keyring" && k < replace_idx {
        assert!(matches!(err, ChangeError::KeyringUnreadable(_)) && store.is_locked());
    } else if k == replace_idx + 1 {
        assert!(matches!(err, ChangeError::Uncertain(_)) && store.is_locked());
    } else if k <= replace_idx {
        assert!(matches!(err, ChangeError::NotCommitted(_)) && !store.is_locked());
    } else {
        assert!(matches!(err, ChangeError::Cleanup(CleanupIssue::Floor(_))) && store.is_locked());
    }
}

#[test]
fn desktop_single_fault_at_every_call_of_add_enforces_floor_and_lock() {
    let base = build_desk_base();
    let probe = base.world.snapshot();
    let (mut store, fresh) = open_desk_slot(
        &probe,
        &base.keyring,
        base.slot1,
        &base.pwd1,
        MissingFloor::Refuse,
    );
    let f3 = pwd_factor(&base.pwd3);
    probe.clear_calls();
    probe
        .with_env(true, |e| {
            store.add(e, &mut base.rng.clone(), fresh, &NewSlot { factors: &f3 })
        })
        .expect("baseline desktop add");
    let calls = probe.calls();
    let replace_idx = calls
        .iter()
        .position(|c| *c == "root.replace_keyring")
        .unwrap();
    // An add reads keyring at entry and before the commit.
    let reads = calls[..replace_idx]
        .iter()
        .filter(|c| **c == "root.read_keyring");
    assert_eq!(reads.count(), 2);
    for k in 0..calls.len() {
        run_desk_add_fault(&base, &calls, k, replace_idx);
    }
}
