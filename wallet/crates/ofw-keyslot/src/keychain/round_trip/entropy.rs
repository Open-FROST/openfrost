//! Replay each native enrollment with one failed draw at a time.

use super::*;
use crate::{Env, Fresh};

#[derive(Clone, Copy)]
enum Action {
    Create,
    Add,
    Replace,
}

fn run(
    env: &mut Env<'_>,
    rng: &mut ScriptedEntropy,
    action: Action,
    base: Option<(Store, Fresh)>,
) -> Result<(), ChangeError> {
    let Some((mut store, fresh)) = base else {
        return Store::create(env, rng, Platform::Desktop, &ONLY).map(drop);
    };
    let old = store.slot_ids()[0];
    match action {
        Action::Add => store.add(env, rng, fresh, &ONLY),
        Action::Replace => store.replace(env, rng, fresh, old, &ONLY),
        Action::Create => unreachable!(),
    }
    .map(drop)
}

fn unchanged(world: &FakeWorld, before: &FakeWorld, items: &Items, old: Option<&str>) {
    let disk = world.0.borrow();
    let original = before.0.borrow();
    assert_eq!(disk.durable_keyring, original.durable_keyring);
    assert_eq!(disk.volatile_keyring, original.volatile_keyring);
    assert!(disk.volatile_temp.is_none() && disk.durable_temp.is_none());
    assert_eq!(disk.floor, original.floor);
    assert!(disk.states.keys().eq(original.states.keys()));
    assert!(items.values.keys().map(String::as_str).eq(old));
    if let Some(name) = old {
        assert!(items.values[name].as_bytes() == MATERIAL);
    }
    let new = items.deposited.iter().skip(usize::from(old.is_some()));
    assert!(items.deleted.iter().eq(new.map(|(names, _)| names)));
}

fn baseline_store(
    items: &mut Items,
    world: &FakeWorld,
    rng: &mut ScriptedEntropy,
    floor: bool,
) -> (Store, Fresh) {
    rng.queue(Draw::KeychainSecret, MATERIAL.to_vec());
    let pair = items.run(world, |env| {
        if !floor {
            env.floor = None;
        }
        let mut store = Store::create(env, rng, Platform::Desktop, &ONLY).unwrap();
        let old = store.slot_ids()[0];
        let fresh = store.reauthenticate(env, old, &Inputs::default()).unwrap();
        (store, fresh)
    });
    assert_wiped(3);
    rng.clear_log();
    pair
}

fn attempt(action: Action, floor: bool, fail: Option<usize>) -> ScriptedEntropy {
    let world = FakeWorld::new();
    let mut items = Items::default();
    let mut rng = ScriptedEntropy::new();
    let base = (!matches!(action, Action::Create))
        .then(|| baseline_store(&mut items, &world, &mut rng, floor));
    let before = world.snapshot();
    let old = items.values.keys().next().cloned();
    if let Some(index) = fail {
        rng.fail_at(index);
    }
    let result = items.run(&world, |env| {
        if !floor {
            env.floor = None;
        }
        run(env, &mut rng, action, base)
    });
    if fail.is_some() {
        let cause = ChangeCause::Entropy(EntropyError);
        assert_eq!(result, Err(ChangeError::NotCommitted(cause)));
        unchanged(&world, &before, &items, old.as_deref());
        let drew_secret = rng.log().iter().any(|(d, _)| *d == Draw::KeychainSecret);
        assert_wiped(usize::from(drew_secret));
    } else {
        result.unwrap();
        assert_wiped(2);
    }
    rng
}

#[test]
fn every_native_enrollment_draw_fails_cleanly_with_and_without_floor() {
    let _checks = watch_drops();
    for floor in [false, true] {
        for action in [Action::Create, Action::Add, Action::Replace] {
            let baseline = attempt(action, floor, None);
            for required in [Draw::KeychainSecret, Draw::WrapEphemeral, Draw::SlotSetR] {
                assert!(baseline.log().iter().any(|(draw, _)| *draw == required));
            }
            for index in 0..baseline.log().len() {
                let failed = attempt(action, floor, Some(index));
                assert_eq!(failed.log(), &baseline.log()[..=index]);
            }
        }
    }
}
