use crate::change::{ChangeError, NewFactor, NewSlot};
use crate::fakes::{FakeWorld, ScriptedEntropy};
use crate::format::{Keyring, Platform};
use crate::hardware::binding::BindingKey;
use crate::open::{Inputs, OpenError};
use crate::platform::{binding_alias, state_dir_name, BIND_ALIAS_PREFIX};
use crate::store::Store;

use super::tests_crash_helpers::{build_base_fixture, open_slot, BaseFixture};

fn baseline_replace_calls(base: &BaseFixture) -> Vec<&'static str> {
    let world = base.world.snapshot();
    let mut rng = base.rng.clone();
    let (mut store, fresh) = open_slot(&world, &base.keyring, base.slot1);
    let replacement = NewSlot {
        factors: &[NewFactor::PhonePin, NewFactor::Fingerprint],
    };
    world.clear_calls();
    world
        .with_env(false, |e| {
            store.replace(e, &mut rng, fresh, base.slot2, &replacement)
        })
        .expect("baseline replace");
    world.calls()
}

struct ReplaceFaultCtx {
    calls: Vec<&'static str>,
    entry_read_idx: usize,
    erase_read_idx: usize,
    commit_read_idx: usize,
    replace_idx: usize,
    adopt_idx: usize,
    step7_read_idx: usize,
    old_gen: u64,
    old_state: String,
    old_bind: String,
    orig_aliases: usize,
}

fn make_fault_ctx(world: &FakeWorld, store: &Store, calls: &[&'static str]) -> ReplaceFaultCtx {
    let first_erase = calls.iter().position(|c| *c == "root.erase_state").unwrap();
    let write_idx = calls.iter().position(|c| *c == "root.write_temp").unwrap();
    let replace_idx = calls
        .iter()
        .position(|c| *c == "root.replace_keyring")
        .unwrap();
    let adopt_idx = calls.iter().position(|c| *c == "states.adopt").unwrap();
    let step7_read_idx = calls
        .iter()
        .rposition(|c| *c == "root.read_keyring")
        .unwrap();
    // A phone change without a floor reads keyring first, at entry.
    assert_eq!(calls[0], "root.read_keyring");
    ReplaceFaultCtx {
        calls: calls.to_vec(),
        entry_read_idx: 0,
        erase_read_idx: first_erase - 1,
        commit_read_idx: write_idx - 1,
        replace_idx,
        adopt_idx,
        step7_read_idx,
        old_gen: store.generation(),
        old_state: state_dir_name(store.state_gen()),
        old_bind: binding_alias(store.binding_id()),
        orig_aliases: world.0.borrow().keystore.len(),
    }
}

/// Checks that a refused keyring read at call `k` deleted nothing: every key the change made
/// before the fault stays, and no deletion or erase follows the fault.
fn assert_made_kept(world: &FakeWorld, calls: &[&str], k: usize, orig_aliases: usize) {
    let made = calls[..k]
        .iter()
        .filter(|c| **c == "keystore.create")
        .count();
    assert_eq!(world.0.borrow().keystore.len(), orig_aliases + made, "{k}");
    let after = world.calls();
    assert!(!after[k..].contains(&"keystore.delete"), "{k}");
    assert!(!after[k..].contains(&"root.erase_state"), "{k}");
}

fn run_replace_fault(base: &BaseFixture, k: usize, calls: &[&'static str], seen: &mut [bool; 4]) {
    let world = base.world.snapshot();
    let mut rng = base.rng.clone();
    let (mut store, fresh) = open_slot(&world, &base.keyring, base.slot1);
    let ctx = make_fault_ctx(&world, &store, calls);
    let rep = NewSlot {
        factors: &[NewFactor::PhonePin, NewFactor::Fingerprint],
    };
    world.clear_calls();
    world.set_fail_once_at(Some(k));
    let err = world
        .with_env(false, |e| {
            store.replace(e, &mut rng, fresh, base.slot2, &rep)
        })
        .expect_err("injected fault must fail");
    world.set_fail_once_at(None);
    check_fault_outcome(&world, &mut store, base.slot1, err, k, &ctx, seen);
}

fn assert_pre_commit_intact(world: &FakeWorld, ctx: &ReplaceFaultCtx) {
    let inner = world.0.borrow();
    assert_eq!(inner.states.len(), 1);
    assert!(inner.states.contains_key(&ctx.old_state));
    assert_eq!(inner.keystore.len(), ctx.orig_aliases);
    assert!(inner.volatile_temp.is_none());
}

fn check_pre_adopt_fault(
    world: &FakeWorld,
    store: &Store,
    err: ChangeError,
    k: usize,
    ctx: &ReplaceFaultCtx,
    seen: &mut [bool; 4],
) {
    if k == ctx.entry_read_idx {
        assert!(matches!(err, ChangeError::KeyringUnreadable(_)) && store.is_locked());
        assert_pre_commit_intact(world, ctx);
    } else if k == ctx.erase_read_idx {
        assert!(matches!(err, ChangeError::KeyringUnreadable(_)) && store.is_locked());
        assert_eq!(world.0.borrow().states.len(), 1);
        assert_made_kept(world, &ctx.calls, k, ctx.orig_aliases);
    } else if k == ctx.commit_read_idx {
        assert!(matches!(err, ChangeError::KeyringUnreadable(_)) && store.is_locked());
        assert_kept_both(world);
        assert_made_kept(world, &ctx.calls, k, ctx.orig_aliases);
    } else if k == ctx.replace_idx + 1 {
        assert!(matches!(err, ChangeError::Uncertain(_)) && store.is_locked());
        seen[1] = true;
        assert_kept_both(world);
        assert_made_kept(world, &ctx.calls, k, ctx.orig_aliases);
    } else {
        assert!(matches!(err, ChangeError::NotCommitted(_)));
        seen[0] = true;
        assert_pre_commit_intact(world, ctx);
    }
}

fn check_fault_outcome(
    world: &FakeWorld,
    store: &mut Store,
    slot1: crate::SlotId,
    err: ChangeError,
    k: usize,
    ctx: &ReplaceFaultCtx,
    seen: &mut [bool; 4],
) {
    if k < ctx.adopt_idx {
        check_pre_adopt_fault(world, store, err, k, ctx, seen);
    } else if k == ctx.adopt_idx {
        assert!(matches!(err, ChangeError::Damaged(_)));
        seen[2] = true;
        // A failed adoption skips step 7, so the old and new states and keys all stay.
        assert_kept_both(world);
        assert_made_kept(world, &ctx.calls, k, ctx.orig_aliases);
        let inner = world.0.borrow();
        assert!(inner.states.contains_key(&ctx.old_state));
        assert!(inner.keystore.contains_key(&ctx.old_bind));
    } else if k == ctx.step7_read_idx {
        assert!(matches!(err, ChangeError::Cleanup(_)) && store.is_locked());
        assert_eq!(world.0.borrow().states.len(), 2);
        seen[3] = true;
    } else {
        assert!(matches!(err, ChangeError::Cleanup(_)) && store.is_locked());
        assert_eq!(store.generation(), ctx.old_gen + 1);
        seen[3] = true;
        let (reopened, _) = open_slot(world, store.keyring(), slot1);
        assert_eq!(reopened.cleanup_issue(), None);
        assert_eq!(world.0.borrow().states.len(), 1);
    }
}

fn assert_kept_both(world: &FakeWorld) {
    let inner = world.0.borrow();
    assert_eq!(inner.states.len(), 2);
    let binds = inner
        .keystore
        .keys()
        .filter(|a| a.starts_with(BIND_ALIAS_PREFIX))
        .count();
    assert_eq!(binds, 2);
}

#[test]
fn single_fault_at_every_call_of_replace_covers_all_change_error_classes() {
    let base = build_base_fixture();
    let calls = baseline_replace_calls(&base);
    let mut seen = [false; 4];
    for k in 0..calls.len() {
        run_replace_fault(&base, k, &calls, &mut seen);
    }
    assert_eq!(seen, [true; 4]);
}

fn run_add_fault(base: &BaseFixture, calls: &[&str], k: usize, replace_idx: usize) {
    let commit_read_idx = calls.iter().position(|c| *c == "root.write_temp").unwrap() - 1;
    let world = base.world.snapshot();
    let mut rng = base.rng.clone();
    let orig_aliases = world.0.borrow().keystore.len();
    let (mut store, fresh) = open_slot(&world, &base.keyring, base.slot1);
    let new_slot = NewSlot {
        factors: &[NewFactor::PhonePin],
    };
    world.clear_calls();
    world.set_fail_once_at(Some(k));
    let err = world
        .with_env(false, |env| store.add(env, &mut rng, fresh, &new_slot))
        .expect_err("add fault");
    world.set_fail_once_at(None);
    if k == 0 || k == commit_read_idx {
        assert!(matches!(err, ChangeError::KeyringUnreadable(_)) && store.is_locked());
        // Nothing is deleted, so the new slot's PIN key made before the commit read stays for
        // the next unlock's cleanup.
        assert_made_kept(&world, calls, k, orig_aliases);
    } else if k > replace_idx {
        assert!(matches!(err, ChangeError::Uncertain(_)) && store.is_locked());
        assert_made_kept(&world, calls, k, orig_aliases);
    } else {
        assert!(matches!(err, ChangeError::NotCommitted(_)));
        assert_eq!(world.0.borrow().keystore.len(), orig_aliases);
    }
}

#[test]
fn single_fault_at_every_call_of_add_rolls_back_refuses_or_leaves_uncertain() {
    let base = build_base_fixture();
    let world = base.world.snapshot();
    let mut rng = base.rng.clone();
    let (mut store, fresh) = open_slot(&world, &base.keyring, base.slot1);
    let new_slot = NewSlot {
        factors: &[NewFactor::PhonePin],
    };
    world.clear_calls();
    world
        .with_env(false, |env| store.add(env, &mut rng, fresh, &new_slot))
        .unwrap();
    let calls = world.calls();
    assert_eq!(calls[0], "root.read_keyring");
    let replace_idx = calls
        .iter()
        .position(|c| *c == "root.replace_keyring")
        .unwrap();
    for k in 0..calls.len() {
        run_add_fault(&base, &calls, k, replace_idx);
    }
}

fn assert_phone_byte_flips_fail(world: &FakeWorld, raw: &[u8], idx: usize) {
    for bit in 0..8u8 {
        let mut mutated = raw.to_vec();
        mutated[idx] ^= 1u8 << bit;
        let Ok(parsed) = Keyring::parse(&mutated, Platform::Phone) else {
            continue;
        };
        let mutated_slot = parsed.slots()[0].id;
        let err = world
            .with_env(false, |env| {
                let unpinned = BindingKey::unpinned(parsed.header().binding_id);
                Store::open_without_floor(env, &parsed, mutated_slot, &Inputs::default(), unpinned)
            })
            .expect_err("bit flip must never open");
        assert!(!matches!(
            err,
            OpenError::SlotNotFound | OpenError::Cleanup(_)
        ));
    }
}

#[test]
fn phone_keyring_single_bit_flip_in_every_byte_never_opens() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let spec = NewSlot {
        factors: &[NewFactor::PhonePin, NewFactor::Fingerprint],
    };
    let store = world
        .with_env(false, |e| {
            Store::create(e, &mut rng, Platform::Phone, &spec)
        })
        .expect("create");
    let slot_id = store.slot_ids()[0];
    assert!(world
        .with_env(false, |env| {
            Store::open_without_floor(
                env,
                store.keyring(),
                slot_id,
                &Inputs::default(),
                store.binding_key(),
            )
        })
        .is_ok());
    let raw = store.keyring().to_bytes();
    for idx in 0..raw.len() {
        assert_phone_byte_flips_fail(&world, &raw, idx);
    }
}
