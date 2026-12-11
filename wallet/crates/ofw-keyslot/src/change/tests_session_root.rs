//! Session numbers stay unique across `Root` instances, the state key checks the session, and an
//! open that fails after its slot opened still supersedes older handles.

use super::tests::open_phone;
use super::tests_session::{assert_wiped_and_locked, restore_keyring, two_slot_pin_and_pwd};
use super::{ChangeError, Rekey};
use crate::cleanup::CleanupError;
use crate::fakes::FakeWorld;
use crate::keys::SlotId;
use crate::open::{Inputs, MissingFloor, OpenError};
use crate::password::Password;
use crate::platform::state_dir_name;
use crate::store::{Locked, Store};

/// Opens `slot` as a caller does after it drops its `Root` and opens a new one for the same
/// directory, whose session starts at zero.
fn open_on_new_root(world: &FakeWorld, slot: SlotId) -> (Store, crate::Fresh) {
    world.0.borrow_mut().session = 0;
    open_phone(world, slot, None)
}

#[test]
fn a_new_root_instance_keeps_the_superseded_handle_stale() {
    let pwd = Password::from_bytes(b"new-root-session").unwrap();
    let (world, mut rng, s1, s2, old_bytes) = two_slot_pin_and_pwd(&pwd);
    let (mut store_a, fresh_a) = open_on_new_root(&world, s1);
    let (mut store_b, fresh_b) = open_on_new_root(&world, s1);
    assert_ne!(store_a.session_id(), store_b.session_id());
    world
        .with_env(false, |e| store_b.remove(e, &mut rng, fresh_b, s2, &[s1]))
        .expect("handle B removes password slot");
    let b_state = state_dir_name(store_b.state_gen());
    let b_key_id = world.0.borrow().states[&b_state].key_id;

    restore_keyring(&world, &old_bytes);
    let hooks_a = store_a.record_secret_drops();
    world.clear_calls();
    let req = Rekey::Requested(fresh_a);
    let err = world
        .with_env(false, |e| store_a.rekey(e, &mut rng, req))
        .unwrap_err();
    assert_eq!(err, ChangeError::StaleStore);
    assert!(world.calls().is_empty());
    assert_wiped_and_locked(&store_a, hooks_a);
    assert_eq!(world.0.borrow().states[&b_state].key_id, b_key_id);
}

#[test]
fn a_superseded_handle_refuses_the_state_key_and_wipes() {
    let pwd = Password::from_bytes(b"state-key-stales").unwrap();
    let (world, _, s1, _, _) = two_slot_pin_and_pwd(&pwd);
    let (mut store_a, _) = open_phone(&world, s1, None);
    let live_key = world
        .with_env(false, |e| store_a.state_key(e))
        .expect("live handle derives the state key");
    let (mut store_b, _) = open_phone(&world, s1, None);
    let hooks_a = store_a.record_secret_drops();

    let stale = world.with_env(false, |e| store_a.state_key(e));
    assert_eq!(stale.err(), Some(Locked));
    assert_wiped_and_locked(&store_a, hooks_a);
    let fresh_key = world
        .with_env(false, |e| store_b.state_key(e))
        .expect("newest handle derives the state key");
    assert_eq!(fresh_key.as_bytes(), live_key.as_bytes());
}

#[test]
fn an_open_whose_cleanup_fails_still_supersedes_older_handles() {
    let pwd = Password::from_bytes(b"failed-open-wins").unwrap();
    let (world, _, s1, _, _) = two_slot_pin_and_pwd(&pwd);
    let (mut store_a, _) = open_phone(&world, s1, None);
    let kr = store_a.keyring().clone();

    world.0.borrow_mut().fail_sync_root = true;
    let err = world
        .with_env(false, |e| {
            Store::open(e, &kr, s1, &Inputs::default(), MissingFloor::Refuse)
        })
        .unwrap_err();
    world.0.borrow_mut().fail_sync_root = false;

    assert!(matches!(err, OpenError::Cleanup(CleanupError::Sync(_))));
    let stale = world.with_env(false, |e| store_a.state_key(e));
    assert_eq!(stale.err(), Some(Locked));
}
