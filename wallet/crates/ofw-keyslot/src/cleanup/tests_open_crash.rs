//! Crash sweeps across every platform call of `Store::open`'s built-in post-unlock cleanup.

use super::tests_crash_helpers::{
    assert_clean_phone_world, build_base_fixture, open_slot, run_op, OpKind,
};
use super::tests_desktop_helpers::{build_desk_base, open_desk_slot, run_desk_op};
use crate::change::ChangeError;
use crate::fakes::FakeWorld;
use crate::format::{Keyring, Platform};
use crate::keys::SlotId;
use crate::open::{Inputs, MissingFloor};
use crate::password::Password;
use crate::platform::state_dir_name;
use crate::store::{start, Start, Store};

fn build_dirty_phone_world() -> (FakeWorld, Keyring, SlotId) {
    let base = build_base_fixture();
    let (baseline, res) = run_op(&base, OpKind::Remove, None);
    res.expect("baseline phone remove");
    let sync_idx = baseline
        .calls
        .iter()
        .position(|c| *c == "root.replace_keyring")
        .expect("replace_keyring")
        + 1;
    let (snap, res) = run_op(&base, OpKind::Remove, Some(sync_idx));
    assert!(matches!(res, Err(ChangeError::Uncertain(_))));
    snap.world.restart_without_power_loss();
    let Start::Keyring(kr) = snap
        .world
        .with_env(false, |e| start(e, Platform::Phone))
        .expect("start dirty phone")
    else {
        panic!("expected phone keyring");
    };
    (snap.world, kr, base.slot1)
}

fn verify_phone_open_recovery(world: FakeWorld, slot: SlotId, power_loss: bool) {
    if power_loss {
        world.power_loss();
    } else {
        world.restart_without_power_loss();
    }
    let Start::Keyring(kr) = world
        .with_env(false, |e| start(e, Platform::Phone))
        .expect("start after open cleanup crash")
    else {
        panic!("phone keyring must remain");
    };
    let (store, _) = open_slot(&world, &kr, slot);
    assert_eq!(store.cleanup_issue(), None);
    assert_clean_phone_world(&world, &store);
    world.power_loss();
    let Start::Keyring(kr2) = world
        .with_env(false, |e| start(e, Platform::Phone))
        .expect("start after second power loss")
    else {
        panic!("phone keyring must survive second power loss");
    };
    assert_eq!(kr2, *store.keyring());
    let (reopened, _) = open_slot(&world, &kr2, slot);
    assert_eq!(reopened.cleanup_issue(), None);
    assert_clean_phone_world(&world, &reopened);
}

#[test]
fn open_cleanup_crash_sweep_phone_under_both_power_outcomes() {
    let (dirty, kr, slot) = build_dirty_phone_world();
    let probe = dirty.snapshot();
    probe.clear_calls();
    let _ = open_slot(&probe, &kr, slot);
    let calls = probe.calls();
    assert!(calls.contains(&"root.sync_keyring"));
    assert!(calls.contains(&"root.erase_state"));
    assert!(calls.contains(&"keystore.delete"));

    for k in 0..=calls.len() {
        for power_loss in [true, false] {
            let world = dirty.snapshot();
            world.clear_calls();
            world.set_crash_at(Some(k));
            let _ = world.with_env(false, |e| {
                Store::open(e, &kr, slot, &Inputs::default(), MissingFloor::Refuse)
            });
            verify_phone_open_recovery(world, slot, power_loss);
        }
    }
}

fn build_dirty_desktop_world() -> (FakeWorld, Keyring, SlotId, Password) {
    let base = build_desk_base();
    let (baseline, res) = run_desk_op(&base, OpKind::Rekey, None);
    res.expect("baseline desktop rekey");
    let sync_idx = baseline
        .calls
        .iter()
        .position(|c| *c == "root.replace_keyring")
        .expect("replace_keyring")
        + 1;
    let (snap, res) = run_desk_op(&base, OpKind::Rekey, Some(sync_idx));
    assert!(matches!(res, Err(ChangeError::Uncertain(_))));
    snap.world.restart_without_power_loss();
    let Start::Keyring(kr) = snap
        .world
        .with_env(true, |e| start(e, Platform::Desktop))
        .expect("start dirty desktop")
    else {
        panic!("expected desktop keyring");
    };
    (snap.world, kr, base.slot1, base.pwd1)
}

fn assert_desktop_clean_and_floor(world: &FakeWorld, store: &Store) {
    let inner = world.0.borrow();
    assert_eq!(
        inner.states.keys().cloned().collect::<Vec<_>>(),
        vec![state_dir_name(store.state_gen())]
    );
    assert_eq!(
        inner.floor.get(&store.store_id()),
        Some(&store.generation())
    );
}

fn verify_desktop_open_recovery(world: FakeWorld, slot: SlotId, pwd: &Password, power_loss: bool) {
    if power_loss {
        world.power_loss();
    } else {
        world.restart_without_power_loss();
    }
    let Start::Keyring(kr) = world
        .with_env(true, |e| start(e, Platform::Desktop))
        .expect("start after desktop open cleanup crash")
    else {
        panic!("desktop keyring must remain");
    };
    let (store, _) = open_desk_slot(&world, &kr, slot, pwd, MissingFloor::Refuse);
    assert_eq!(store.cleanup_issue(), None);
    assert_desktop_clean_and_floor(&world, &store);
    world.power_loss();
    let Start::Keyring(kr2) = world
        .with_env(true, |e| start(e, Platform::Desktop))
        .expect("start after second power loss")
    else {
        panic!("desktop keyring must survive second power loss");
    };
    assert_eq!(kr2, *store.keyring());
}

#[test]
fn open_cleanup_crash_sweep_desktop_under_both_power_outcomes() {
    let (dirty, kr, slot, pwd) = build_dirty_desktop_world();
    let probe = dirty.snapshot();
    probe.clear_calls();
    let _ = open_desk_slot(&probe, &kr, slot, &pwd, MissingFloor::Refuse);
    let calls = probe.calls();
    let cleanup_start = calls
        .iter()
        .position(|c| *c == "root.sync_keyring")
        .expect("sync_keyring")
        - 2;
    assert!(calls[cleanup_start..].contains(&"root.erase_state"));
    assert!(calls[cleanup_start..].contains(&"floor.raise"));
    let inputs = Inputs {
        password: Some(&pwd),
    };

    for k in cleanup_start..=calls.len() {
        for power_loss in [true, false] {
            let world = dirty.snapshot();
            world.clear_calls();
            world.set_crash_at(Some(k));
            let _ = world.with_env(true, |e| {
                Store::open(e, &kr, slot, &inputs, MissingFloor::Refuse)
            });
            verify_desktop_open_recovery(world, slot, &pwd, power_loss);
        }
    }
}
