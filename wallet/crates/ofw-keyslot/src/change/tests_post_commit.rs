//! Watch the session that is live when a post-commit adapter unwinds.
use super::tests_session::assert_wiped_and_locked;
use super::*;
use crate::fakes::{FakeWorld, ScriptedEntropy};
use crate::keychain::fake::Items;
use crate::Inputs;
use std::cell::RefCell;
use std::panic::{catch_unwind, AssertUnwindSafe};

thread_local! {
    static WATCH: RefCell<Option<Vec<ofw_secret::DropHook>>> = const { RefCell::new(None) };
}

pub(crate) fn observe(store: &mut Store) {
    WATCH.with_borrow_mut(|watch| {
        if let Some(hooks) = watch {
            *hooks = store.record_secret_drops();
        }
    });
}

const SLOT: NewSlot<'static> = NewSlot {
    factors: &[NewFactor::Keychain],
};

fn setup() -> (FakeWorld, ScriptedEntropy, Items, Store, Fresh) {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let mut items = Items::default();
    let mut store = items
        .run(&world, |e| {
            Store::create(e, &mut rng, Platform::Desktop, &SLOT)
        })
        .unwrap();
    let old = store.slot_ids()[0];
    let fresh = items
        .run(&world, |e| store.reauthenticate(e, old, &Inputs::default()))
        .unwrap();
    (world, rng, items, store, fresh)
}

fn check_panic(message: &str, add: bool) {
    let (world, mut rng, mut items, mut store, fresh) = setup();
    let old = store.slot_ids()[0];
    WATCH.set(Some(store.record_secret_drops()));
    world.0.borrow_mut().panic_adopt = message == "adopt unwound";
    world.0.borrow_mut().panic_raise = message == "raise unwound";
    items.panic_delete_once = message == "delete unwound";
    let panic = catch_unwind(AssertUnwindSafe(|| {
        items.run(&world, |e| {
            if add {
                store.add(e, &mut rng, fresh, &SLOT)
            } else {
                store.replace(e, &mut rng, fresh, old, &SLOT)
            }
        })
    }))
    .unwrap_err();
    assert_eq!(panic.downcast_ref::<&str>(), Some(&message));
    assert_wiped_and_locked(&store, WATCH.take().unwrap());
    assert!(items.values.contains_key(items.deposited[1].0.account()));
    assert!(!items.deleted.contains(&items.deposited[1].0));
}

#[test]
fn adoption_panic_locks_the_previous_session() {
    check_panic("adopt unwound", false);
}

#[test]
fn retirement_panic_locks_the_replacement_session() {
    check_panic("delete unwound", false);
}

#[test]
fn floor_panic_locks_the_added_slot_session() {
    check_panic("raise unwound", true);
}
