//! Crash and fault sweeps over every numbered root, state, floor and Enclave call.

use std::collections::BTreeSet;

use super::live_enclave_tags;
use crate::fakes::{FakeWorld, ScriptedEntropy};
use crate::hardware::fake::{Devices, SECURITY, TOUCH};
use crate::*;

const FIDO_SLOT: NewSlot<'static> = NewSlot {
    factors: &[SECURITY],
};
const TOUCH_SLOT: NewSlot<'static> = NewSlot {
    factors: &[TOUCH, SECURITY],
};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Op {
    Create,
    Add,
    Remove,
    Replace,
    Rekey,
    OpenCleanup,
    EraseThenCreate,
}

#[derive(Clone, Copy, Debug)]
enum Stop {
    PowerLoss(usize),
    Crash(usize),
    Fault(usize),
}

/// A store with one plain slot and one Touch ID slot, or an empty root.
struct Rig {
    dev: Devices,
    world: FakeWorld,
    rng: ScriptedEntropy,
    platform: Platform,
    store: Option<Store>,
    /// Keys that an erase without a keyring must leave in the Enclave.
    abandoned: BTreeSet<String>,
}

impl Rig {
    fn empty(platform: Platform) -> Self {
        Self {
            dev: Devices::default(),
            world: FakeWorld::new(),
            rng: ScriptedEntropy::new(),
            platform,
            store: None,
            abandoned: BTreeSet::new(),
        }
    }

    fn create(&mut self, slot: &NewSlot<'_>) -> Result<(), ChangeError> {
        let (rng, platform) = (&mut self.rng, self.platform);
        let made = self
            .dev
            .run(&self.world, |e| Store::create(e, rng, platform, slot));
        self.store = Some(made?);
        Ok(())
    }

    fn change(&mut self, op: Op) -> Result<(), ChangeError> {
        let (rng, store) = (&mut self.rng, self.store.as_mut().unwrap());
        let slots = store.keyring().slots();
        let (plain, touch) = match slots {
            [only] => (only.id, only.id),
            [a, b] if a.entries.len() < b.entries.len() => (a.id, b.id),
            [a, b] => (b.id, a.id),
            _ => panic!("fixture has at most two slots"),
        };
        let fresh = Fresh::new(store.store_id(), store.generation());
        self.dev.run(&self.world, |e| match op {
            Op::Add => store.add(e, rng, fresh, &TOUCH_SLOT).map(|_| ()),
            Op::Remove => store.remove(e, rng, fresh, touch, &[plain]),
            Op::Replace => store.replace(e, rng, fresh, touch, &TOUCH_SLOT).map(|_| ()),
            _ => store.rekey(e, rng, Rekey::Requested(fresh)),
        })
    }

    /// Opens every slot. Returns whether one reported a problem.
    fn open_all(&mut self) -> bool {
        let platform = self.platform;
        let started = self.dev.run(&self.world, |e| start(e, platform));
        let Ok(Start::Keyring(kr)) = started else {
            return true;
        };
        let mut troubled = false;
        for slot in kr.slots() {
            let opened = self.dev.run(&self.world, |e| {
                Store::open(e, &kr, slot.id, &Inputs::default(), MissingFloor::Accept)
            });
            troubled |= opened.map_or(true, |(store, _)| store.cleanup_issue().is_some());
        }
        troubled
    }

    fn erase(&mut self) -> Result<(), CleanupError> {
        let platform = self.platform;
        assert_eq!(self.world.0.borrow().volatile_keyring, None);
        self.abandoned.extend(self.dev.chip.keys.keys().cloned());
        self.dev
            .run(&self.world, |e| erase_enclave_keys(e, platform))
    }

    /// Runs `op` and says whether it reported a problem.
    fn run(&mut self, op: Op) -> bool {
        match op {
            Op::Create => self.create(&TOUCH_SLOT).is_err(),
            Op::OpenCleanup => self.open_all(),
            Op::EraseThenCreate => self.erase().is_err() || self.create(&TOUCH_SLOT).is_err(),
            _ => self.change(op).is_err(),
        }
    }

    fn position(&self, op: &str) -> usize {
        self.world.calls().iter().rposition(|c| *c == op).unwrap()
    }
}

fn base(platform: Platform) -> Rig {
    let mut rig = Rig::empty(platform);
    rig.create(&FIDO_SLOT).unwrap();
    rig.change(Op::Add).unwrap();
    rig
}

/// Leaves the root as `op` finds it, for example with the record that a crash left behind.
fn prepare(platform: Platform, op: Op) -> Rig {
    let (interrupted, at) = match op {
        Op::Create => return Rig::empty(platform),
        Op::OpenCleanup => (Op::Remove, "states.adopt"),
        Op::EraseThenCreate => (Op::Create, "root.write_temp"),
        _ => return base(platform),
    };
    let mut probe = prepare(platform, interrupted);
    probe.world.clear_calls();
    assert!(!probe.run(interrupted));
    let mut rig = prepare(platform, interrupted);
    rig.world.clear_calls();
    rig.world.set_crash_at(Some(probe.position(at)));
    assert!(rig.run(interrupted));
    rig.world.power_loss();
    rig
}

fn keyring_tags(bytes: Option<&Vec<u8>>, platform: Platform) -> BTreeSet<String> {
    bytes.map_or_else(BTreeSet::new, |bytes| {
        live_enclave_tags(&Keyring::parse(bytes, platform).unwrap())
    })
}

/// Every key that exists is named by the keyring, listed in the record or left by an erase, on disk
/// and in cache.
fn assert_no_orphan(rig: &Rig, context: &str) {
    let w = rig.world.0.borrow();
    for (keyring, record) in [
        (&w.durable_keyring, &w.durable_pending),
        (&w.volatile_keyring, &w.volatile_pending),
    ] {
        let mut known = keyring_tags(keyring.as_ref(), rig.platform);
        if let Some(bytes) = record {
            let record = PendingRecord::parse(bytes).unwrap();
            known.extend(record.entries().iter().map(|e| e.tag().to_string()));
        }
        known.extend(rig.abandoned.iter().cloned());
        for tag in rig.dev.chip.keys.keys() {
            assert!(known.contains(tag), "{context}: {tag} has no record");
        }
    }
}

fn recover(rig: &mut Rig, context: &str) {
    let before: Vec<String> = rig.dev.chip.keys.keys().cloned().collect();
    let platform = rig.platform;
    let started = rig.dev.run(&rig.world, |e| start(e, platform));
    let after: Vec<String> = rig.dev.chip.keys.keys().cloned().collect();
    assert_eq!(before, after, "{context}: start deleted a key");
    match started {
        Ok(Start::Keyring(_)) => assert!(!rig.open_all(), "{context}: open"),
        Ok(Start::Empty) => rig.create(&TOUCH_SLOT).expect(context),
        Err(StartError::PendingRecord(PendingRecordState::Create { .. })) => {
            assert!(rig.create(&TOUCH_SLOT).is_err(), "{context}: create");
            rig.erase().expect(context);
            rig.create(&TOUCH_SLOT).expect(context);
        }
        other => panic!("{context}: {other:?}"),
    }
}

fn assert_converged(rig: &Rig, context: &str) {
    let w = rig.world.0.borrow();
    let held: BTreeSet<String> = rig.dev.chip.keys.keys().cloned().collect();
    let mut expected = keyring_tags(w.durable_keyring.as_ref(), rig.platform);
    expected.extend(rig.abandoned.iter().cloned());
    assert_eq!(held, expected, "{context}: keys");
    assert_eq!(w.durable_pending, None, "{context}: record");
    let deleted = &rig.dev.chip.live_deletes;
    assert!(deleted.is_empty(), "{context}: deleted live {deleted:?}");
}

fn check_stop(platform: Platform, op: Op, stop: Stop) {
    let context = format!("{platform:?} {op:?} {stop:?}");
    let mut rig = prepare(platform, op);
    rig.world.clear_calls();
    match stop {
        Stop::PowerLoss(k) | Stop::Crash(k) => rig.world.set_crash_at(Some(k)),
        Stop::Fault(k) => rig.world.set_fail_once_at(Some(k)),
    }
    assert!(rig.run(op), "{context}: the failure went unreported");
    match stop {
        Stop::PowerLoss(_) => rig.world.power_loss(),
        Stop::Crash(_) | Stop::Fault(_) => rig.world.restart_without_power_loss(),
    }
    assert_no_orphan(&rig, &context);
    recover(&mut rig, &context);
    assert_converged(&rig, &context);
}

fn sweep(op: Op) {
    for platform in [
        Platform::Desktop,
        #[cfg(feature = "mac-signer")]
        Platform::MacSigner,
    ] {
        let mut rig = prepare(platform, op);
        rig.world.clear_calls();
        assert!(!rig.run(op));
        assert_converged(&rig, "no stop");
        let points = rig.world.call_count();
        println!("{platform:?} {op:?}: {points} points");
        for k in 0..points {
            for stop in [Stop::PowerLoss(k), Stop::Crash(k), Stop::Fault(k)] {
                check_stop(platform, op, stop);
            }
        }
    }
}

#[test]
fn sweep_create() {
    sweep(Op::Create);
}

#[test]
fn sweep_add_with_touch_id() {
    sweep(Op::Add);
}

#[test]
fn sweep_remove_a_touch_id_slot() {
    sweep(Op::Remove);
}

#[test]
fn sweep_replace_a_touch_id_slot() {
    sweep(Op::Replace);
}

#[test]
fn sweep_rekey() {
    sweep(Op::Rekey);
}

#[test]
fn sweep_open_after_an_interrupted_removal() {
    sweep(Op::OpenCleanup);
}

#[test]
fn sweep_erase_and_create_after_a_crashed_create() {
    sweep(Op::EraseThenCreate);
}
