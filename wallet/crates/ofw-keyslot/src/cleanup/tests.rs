use super::tests_crash_helpers::open_slot;
use super::{CleanupError, CleanupPlan};
use crate::change::{NewFactor, NewSlot, Rekey};
use crate::fakes::{FakeWorld, ScriptedEntropy};
use crate::format::{FactorKind, Platform};
use crate::password::Password;
use crate::platform::{binding_alias, factor_alias, state_dir_name, KeyRole};
use crate::store::Store;

fn create_phone_pin(world: &FakeWorld, rng: &mut ScriptedEntropy) -> Store {
    let spec = NewSlot {
        factors: &[NewFactor::PhonePin],
    };
    world
        .with_env(false, |env| Store::create(env, rng, Platform::Phone, &spec))
        .unwrap()
}

fn create_desktop_pwd(world: &FakeWorld, rng: &mut ScriptedEntropy, bytes: &[u8]) -> Store {
    let pwd = Password::from_bytes(bytes).unwrap();
    let factors = [NewFactor::Password {
        typed: &pwd,
        retyped: &pwd,
    }];
    world
        .with_env(true, |e| {
            Store::create(e, rng, Platform::Desktop, &NewSlot { factors: &factors })
        })
        .unwrap()
}

fn sample_phone_plan_aliases(kr: &crate::Keyring) -> (Vec<String>, Vec<String>) {
    let slot = &kr.slots()[0];
    let stale_bind = "openfrost.bind.000000000000000000000000000000ff".to_string();
    let stale_other =
        "openfrost.ks.aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.01.1111111111111111".to_string();
    let stale_salt = format!("openfrost.ks.{}.01.ffffffffffffffff", slot.id.to_hex());
    let aliases = vec![
        "openfrost.entropy".into(),
        "openfrost.probe".into(),
        "unrelated.alias".into(),
        stale_other.clone(),
        stale_salt.clone(),
        factor_alias(slot.id, FactorKind::PhonePin, slot.entries[0].salt),
        factor_alias(slot.id, FactorKind::Fingerprint, slot.entries[1].salt),
        stale_bind.clone(),
        binding_alias(kr.header().binding_id),
    ];
    (aliases, vec![stale_bind, stale_other, stale_salt])
}

#[test]
fn cleanup_plan_keeps_live_entries_and_non_keyslot_aliases_on_phone() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let spec = NewSlot {
        factors: &[NewFactor::PhonePin, NewFactor::Fingerprint],
    };
    let store = world
        .with_env(false, |e| {
            Store::create(e, &mut rng, Platform::Phone, &spec)
        })
        .unwrap();
    let kr = store.keyring();
    let stale_state = state_dir_name(99);
    let states = vec![
        "other-file".into(),
        stale_state.clone(),
        state_dir_name(kr.header().state_gen),
    ];
    let (aliases, want_aliases) = sample_phone_plan_aliases(kr);
    let plan = CleanupPlan::from_listings(kr, &states, &aliases);
    assert!(!plan.is_empty());
    assert_eq!(plan.erase_states, vec![stale_state]);
    assert_eq!(plan.delete_aliases, want_aliases);
}

#[test]
fn cleanup_plan_on_desktop_never_touches_phone_aliases() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let store = create_desktop_pwd(&world, &mut rng, b"desktop-clean-1");
    let states = vec![state_dir_name(1), state_dir_name(2)];
    let aliases = vec!["openfrost.bind.11".to_string()];
    let plan = CleanupPlan::from_listings(store.keyring(), &states, &aliases);
    assert_eq!(plan.erase_states, vec![state_dir_name(2)]);
    assert!(plan.delete_aliases.is_empty());
}

#[test]
fn failed_sync_during_cleanup_deletes_nothing() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let mut store = create_phone_pin(&world, &mut rng);
    let stale_state = state_dir_name(9);
    let stale_bind = "openfrost.bind.00000000000000000000000000000009";
    world.insert_dummy_state(&stale_state);
    world.insert_alias(stale_bind, KeyRole::Binding);

    // Call 0 reads the keyring, call 1 is sync_keyring, call 2 is sync_root.
    for fail_call in [1, 2] {
        world.clear_calls();
        world.set_fail_once_at(Some(fail_call));
        let err = world.with_env(false, |env| store.cleanup(env)).unwrap_err();
        world.set_fail_once_at(None);
        assert!(matches!(err, CleanupError::Sync(_)));
        assert!(world.0.borrow().states.contains_key(&stale_state));
        assert!(world.0.borrow().keystore.contains_key(stale_bind));
    }
    world
        .with_env(false, |env| store.cleanup(env))
        .expect("cleanup passes");
    assert!(!world.0.borrow().states.contains_key(&stale_state));
    assert!(!world.0.borrow().keystore.contains_key(stale_bind));
}

#[test]
fn cleanup_detects_sticky_state_and_sticky_alias() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let mut store = create_phone_pin(&world, &mut rng);

    let sticky_state = state_dir_name(5);
    world.insert_dummy_state(&sticky_state);
    world.0.borrow_mut().sticky_states.insert(sticky_state);
    assert_eq!(
        world.with_env(false, |env| store.cleanup(env)),
        Err(CleanupError::StateStillPresent)
    );
    world.0.borrow_mut().sticky_states.clear();
    world
        .with_env(false, |env| store.cleanup(env))
        .expect("state cleaned");

    let sticky_alias = "openfrost.bind.00000000000000000000000000000005";
    world.insert_alias(sticky_alias, KeyRole::Binding);
    world
        .0
        .borrow_mut()
        .sticky_aliases
        .insert(sticky_alias.into());
    assert_eq!(
        world.with_env(false, |env| store.cleanup(env)),
        Err(CleanupError::AliasStillPresent)
    );
}

#[test]
fn desktop_cleanup_raises_missing_floor() {
    let dworld = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let mut dstore = create_desktop_pwd(&dworld, &mut rng, b"desk-floor-clean");
    dworld.0.borrow_mut().floor.clear();
    dworld
        .with_env(true, |env| dstore.cleanup(env))
        .expect("desktop cleanup");
    assert_eq!(dworld.0.borrow().floor.get(&dstore.store_id()), Some(&1));
}

#[test]
fn cleanup_erases_state_directories_before_it_deletes_any_key() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let mut store = create_phone_pin(&world, &mut rng);
    world.insert_dummy_state(&state_dir_name(7));
    world.insert_alias(
        "openfrost.bind.00000000000000000000000000000007",
        KeyRole::Binding,
    );
    world.insert_alias(
        "openfrost.ks.00000000000000000000000000000007.01.0000000000000007",
        KeyRole::PhonePin,
    );
    world.clear_calls();
    world
        .with_env(false, |env| store.cleanup(env))
        .expect("cleanup passes");

    let calls = world.calls();
    let last_erase = calls
        .iter()
        .rposition(|c| *c == "root.erase_state")
        .unwrap();
    let first_delete = calls.iter().position(|c| *c == "keystore.delete").unwrap();
    assert!(last_erase < first_delete);
}

#[test]
fn erased_state_directories_stay_erased_through_a_power_loss() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let mut store = create_phone_pin(&world, &mut rng);

    world
        .with_env(false, |env| store.rekey(env, &mut rng, Rekey::Monthly))
        .unwrap();
    world.power_loss();
    let live = vec![state_dir_name(store.state_gen())];
    assert_eq!(
        world.0.borrow().states.keys().cloned().collect::<Vec<_>>(),
        live
    );

    world.insert_dummy_state(&state_dir_name(9));
    world.with_env(false, |env| store.cleanup(env)).unwrap();
    world.power_loss();
    assert_eq!(
        world.0.borrow().states.keys().cloned().collect::<Vec<_>>(),
        live
    );
}

fn make_uncertain_rekey_world() -> (FakeWorld, crate::SlotId) {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let mut store = create_phone_pin(&world, &mut rng);
    let slot = store.slot_ids()[0];
    let probe = world.snapshot();
    let mut ps = open_slot(&probe, store.keyring(), slot).0;
    probe.clear_calls();
    probe
        .with_env(false, |e| ps.rekey(e, &mut rng.clone(), Rekey::Monthly))
        .unwrap();
    let sync_idx = probe
        .calls()
        .iter()
        .position(|c| *c == "root.sync_root")
        .unwrap();
    world.clear_calls();
    world.set_fail_once_at(Some(sync_idx));
    let err = world
        .with_env(false, |e| store.rekey(e, &mut rng, Rekey::Monthly))
        .unwrap_err();
    world.set_fail_once_at(None);
    assert!(matches!(err, crate::ChangeError::Uncertain(_)));
    (world, slot)
}

fn open_expect_sync_fail(
    world: &FakeWorld,
    kr: &crate::Keyring,
    slot: crate::SlotId,
    sync_kr: bool,
) {
    world.0.borrow_mut().fail_sync_keyring = sync_kr;
    world.0.borrow_mut().fail_sync_root = !sync_kr;
    let err = world
        .with_env(false, |env| {
            Store::open(
                env,
                kr,
                slot,
                &crate::Inputs::default(),
                crate::MissingFloor::Refuse,
            )
        })
        .unwrap_err();
    world.0.borrow_mut().fail_sync_keyring = false;
    world.0.borrow_mut().fail_sync_root = false;
    assert!(matches!(
        err,
        crate::OpenError::Cleanup(CleanupError::Sync(_))
    ));
}

#[test]
fn failed_cleanup_sync_after_uncertain_commit_preserves_old_gen_on_power_loss() {
    let (world, slot) = make_uncertain_rekey_world();
    world.restart_without_power_loss();
    let crate::Start::Keyring(kr2) = world
        .with_env(false, |env| crate::start(env, Platform::Phone))
        .expect("start g+1")
    else {
        panic!("expected keyring at g+1");
    };
    assert_eq!(kr2.header().generation, 2);
    open_expect_sync_fail(&world, &kr2, slot, true);
    open_expect_sync_fail(&world, &kr2, slot, false);
    world.power_loss();
    let crate::Start::Keyring(kr1) = world
        .with_env(false, |env| crate::start(env, Platform::Phone))
        .expect("start after power loss")
    else {
        panic!("expected keyring at g");
    };
    assert_eq!(open_slot(&world, &kr1, slot).0.generation(), 1);
}
