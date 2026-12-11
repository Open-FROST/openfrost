//! A re-key whose step 7 sweeps and verifies every leftover clears the cleanup issue that the
//! open reported, while an add, which deletes nothing, keeps it.

use super::tests::open_phone;
use super::tests_stale::{create_phone, pin_slot};
use super::Rekey;
use crate::cleanup::CleanupError;
use crate::fakes::{FakeWorld, ScriptedEntropy};
use crate::platform::KeyRole;

const STALE_BIND: &str = "openfrost.bind.00000000000000000000000000000077";

#[test]
fn a_full_rekey_sweep_clears_the_cleanup_issue_and_an_add_keeps_it() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let slot = create_phone(&world, &mut rng);
    world.insert_alias(STALE_BIND, KeyRole::Binding);
    world.0.borrow_mut().fail_delete_alias = true;
    let (mut store, fresh) = open_phone(&world, slot, None);
    assert!(matches!(
        store.cleanup_issue(),
        Some(CleanupError::Keystore(_))
    ));
    world.0.borrow_mut().fail_delete_alias = false;

    world
        .with_env(false, |e| store.add(e, &mut rng, fresh, &pin_slot()))
        .expect("add");
    assert!(store.cleanup_issue().is_some(), "an add sweeps nothing");
    assert!(world.0.borrow().keystore.contains_key(STALE_BIND));

    world
        .with_env(false, |e| store.rekey(e, &mut rng, Rekey::Monthly))
        .expect("rekey");
    assert_eq!(store.cleanup_issue(), None);
    assert!(!world.0.borrow().keystore.contains_key(STALE_BIND));
}
