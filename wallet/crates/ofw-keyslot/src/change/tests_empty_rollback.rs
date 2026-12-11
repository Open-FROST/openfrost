//! A change that fails before it made anything still checks its owner before it reports
//! `NotCommitted`, so a keyring swap or a floor rise during the change locks the session.

use super::tests::open_phone;
use super::tests_session::restore_keyring;
use super::tests_stale::{create_phone, disk, pin_slot};
use super::{ChangeError, NewFactor, NewSlot, Rekey};
use crate::entropy::{Draw, Entropy, EntropyError};
use crate::fakes::{FakeWorld, ScriptedEntropy, WorldSwap};
use crate::format::Platform;
use crate::password::Password;
use crate::store::{Locked, Store};

/// Applies `swap` to the world at the first draw and fails that draw, so the change rolls back
/// before it made a key, a state directory or a temp file.
struct SwapThenFail<'a> {
    world: &'a FakeWorld,
    swap: Option<WorldSwap>,
}

impl<'a> SwapThenFail<'a> {
    fn new(world: &'a FakeWorld, swap: WorldSwap) -> Self {
        Self {
            world,
            swap: Some(swap),
        }
    }
}

impl Entropy for SwapThenFail<'_> {
    fn fill(&mut self, _: Draw, _: &mut [u8]) -> Result<(), EntropyError> {
        if let Some(swap) = self.swap.take() {
            self.world.0.borrow_mut().apply_swap(swap);
        }
        Err(EntropyError)
    }
}

fn keyring_swap(bytes: &[u8]) -> WorldSwap {
    WorldSwap {
        keyring: Some(Some(bytes.to_vec())),
        ..Default::default()
    }
}

fn assert_locked(store: &Store) {
    assert!(store.is_locked());
    assert_eq!(store.current_state_key().err(), Some(Locked));
}

/// Runs `change` on a fresh phone store while the first draw swaps the keyring, then checks that
/// the change refused, locked and left everything else as it was.
fn assert_swap_locks_phone_change(
    change: impl FnOnce(&mut Store, &mut crate::Env<'_>, &mut dyn Entropy, crate::Fresh) -> ChangeError,
) {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let slot = create_phone(&world, &mut rng);
    let (mut store, fresh) = open_phone(&world, slot, None);
    let own_keyring = store.keyring().to_bytes();
    let before = disk(&world);

    let mut failing = SwapThenFail::new(&world, keyring_swap(b"another keyring"));
    let err = world.with_env(false, |e| change(&mut store, e, &mut failing, fresh));

    assert_eq!(err, ChangeError::StaleStore);
    assert_locked(&store);
    restore_keyring(&world, &own_keyring);
    assert_eq!(disk(&world), before);
}

#[test]
fn a_keyring_swap_before_a_failed_first_draw_locks_an_add() {
    assert_swap_locks_phone_change(|store, env, rng, fresh| {
        store.add(env, rng, fresh, &pin_slot()).unwrap_err()
    });
}

#[test]
fn a_keyring_swap_before_a_failed_first_draw_locks_a_rekey() {
    assert_swap_locks_phone_change(|store, env, rng, _| {
        store.rekey(env, rng, Rekey::Monthly).unwrap_err()
    });
}

#[test]
fn a_keyring_that_appears_before_a_failed_first_draw_refuses_create() {
    let world = FakeWorld::new();
    let mut failing = SwapThenFail::new(&world, keyring_swap(b"a keyring from elsewhere"));
    let err = world.with_env(false, |e| {
        Store::create(e, &mut failing, Platform::Phone, &pin_slot())
    });
    assert_eq!(err.err(), Some(ChangeError::StoreExists));
    assert!(world.0.borrow().states.is_empty());
    assert!(world.0.borrow().keystore.is_empty());
}

#[test]
fn a_floor_rise_before_a_failed_first_draw_locks_a_desktop_rekey() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let pwd = Password::from_bytes(b"empty-rollback-1").unwrap();
    let factors = [NewFactor::Password {
        typed: &pwd,
        retyped: &pwd,
    }];
    let spec = NewSlot { factors: &factors };
    let mut store = world
        .with_env(true, |e| {
            Store::create(e, &mut rng, Platform::Desktop, &spec)
        })
        .expect("create desktop");
    let before = disk(&world);
    let rise = WorldSwap {
        floor: Some((store.store_id(), 2)),
        ..Default::default()
    };

    let mut failing = SwapThenFail::new(&world, rise);
    let err = world.with_env(true, |e| store.rekey(e, &mut failing, Rekey::Monthly));

    assert_eq!(err, Err(ChangeError::BelowFloor));
    assert_locked(&store);
    assert_eq!(disk(&world), before);
}
