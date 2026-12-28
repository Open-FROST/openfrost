//! The Mac signer trusts only the binding key that created or opened the store.

use super::fake::{Devices, SECURITY, TOUCH};
use crate::fakes::{FakeWorld, ScriptedEntropy};
use crate::*;
use p256::SecretKey;

const MAC: Platform = Platform::MacSigner;
const VOIDED: ChangeError = ChangeError::NotCommitted(ChangeCause::Keystore(KeyError::Voided));
const FIRST: NewSlot<'static> = NewSlot {
    factors: &[SECURITY],
};
const WITH_TOUCH: NewSlot<'static> = NewSlot {
    factors: &[TOUCH, SECURITY],
};

struct Bench {
    dev: Devices,
    world: FakeWorld,
    rng: ScriptedEntropy,
}

impl Bench {
    fn new() -> Self {
        Self {
            dev: Devices::default(),
            world: FakeWorld::new(),
            rng: ScriptedEntropy::new(),
        }
    }

    fn create(&mut self) -> Result<Store, ChangeError> {
        let rng = &mut self.rng;
        self.dev
            .run(&self.world, |e| Store::create(e, rng, MAC, &FIRST))
    }

    fn reauthenticate(&mut self, store: &mut Store) -> Result<Fresh, OpenError> {
        let id = store.slot_ids()[0];
        self.dev.run(&self.world, |e| {
            store.reauthenticate(e, id, &Inputs::default())
        })
    }

    fn add(&mut self, store: &mut Store, fresh: Fresh) -> Result<SlotId, ChangeError> {
        let rng = &mut self.rng;
        self.dev
            .run(&self.world, |e| store.add(e, rng, fresh, &WITH_TOUCH))
    }

    /// Opens every slot of the keyring on disk.
    fn open_all(&mut self) -> Store {
        let disk = self.world.0.borrow().volatile_keyring.clone().unwrap();
        let kr = Keyring::parse(&disk, MAC).unwrap();
        let opened = kr.slots().iter().map(|slot| {
            self.dev.run(&self.world, |e| {
                Store::open(e, &kr, slot.id, &Inputs::default(), MissingFloor::Refuse)
            })
        });
        opened.last().unwrap().unwrap().0
    }

    fn put_binding_key(&mut self, store: &Store, key: SecretKey) -> SecretKey {
        let tag = super::binding::mac_tag(store.binding_id());
        self.dev.chip.keys.insert(tag, key).unwrap()
    }
}

fn other_key() -> SecretKey {
    SecretKey::from_slice(&[0x77; 32]).unwrap()
}

#[test]
fn create_refuses_an_adapter_that_reports_another_public_key() {
    let mut bench = Bench::new();
    bench.dev.chip.mismatch = true;
    // The adapter also denies the deletion, so the record keeps the key for a later erase.
    let err = ChangeError::EnclaveRollback {
        issue: CleanupError::AliasStillPresent,
        cause: Some(ChangeCause::Keystore(KeyError::Voided)),
    };
    assert_eq!(bench.create().unwrap_err(), err);
    assert!(bench.world.0.borrow().volatile_pending.is_some());
    assert!(bench.dev.chip.peers.is_empty());
    assert!(bench.world.0.borrow().volatile_keyring.is_none());
}

#[test]
fn a_binding_key_swapped_before_a_change_commits_nothing() {
    let mut bench = Bench::new();
    let mut store = bench.create().unwrap();
    for reopened in [false, true] {
        if reopened {
            store = bench.open_all();
        }
        let before = store.keyring().to_bytes();
        let fresh = bench.reauthenticate(&mut store).unwrap();
        let real = bench.put_binding_key(&store, other_key());
        assert_eq!(bench.add(&mut store, fresh).unwrap_err(), VOIDED);
        let err = bench.reauthenticate(&mut store).unwrap_err();
        assert_eq!(err, OpenError::BindingKey(KeyError::Voided));
        assert_eq!(bench.world.0.borrow().volatile_keyring, Some(before));
        bench.put_binding_key(&store, real);
    }
    bench.open_all();
}

#[test]
fn a_binding_key_swapped_during_the_new_slots_prompt_commits_nothing() {
    let mut bench = Bench::new();
    let mut store = bench.create().unwrap();
    let fresh = bench.reauthenticate(&mut store).unwrap();
    bench.add(&mut store, fresh).unwrap();
    let before = store.keyring().to_bytes();
    let fresh = bench.reauthenticate(&mut store).unwrap();
    let tag = super::binding::mac_tag(store.binding_id());
    let real = bench.dev.chip.keys[&tag].clone();
    bench.dev.chip.swap_during_prompt = Some((tag, other_key()));
    assert_eq!(bench.add(&mut store, fresh).unwrap_err(), VOIDED);
    assert!(bench.dev.chip.swap_during_prompt.is_none());
    assert_eq!(bench.world.0.borrow().volatile_keyring, Some(before));
    bench.put_binding_key(&store, real);
    assert_eq!(bench.open_all().slot_ids().len(), 2);
}

#[test]
fn a_monthly_rekey_works_when_the_old_binding_key_is_gone() {
    let mut bench = Bench::new();
    let mut store = bench.create().unwrap();
    bench.dev.chip.keys.clear();
    let rng = &mut bench.rng;
    bench
        .dev
        .run(&bench.world, |e| store.rekey(e, rng, Rekey::Monthly))
        .unwrap();
    assert_eq!(bench.dev.chip.keys.len(), 1);
    assert!(bench.world.0.borrow().volatile_pending.is_none());
    assert_eq!(bench.open_all().generation(), 2);
}

#[test]
fn each_agreement_reads_the_public_key_once() {
    let mut bench = Bench::new();
    let mut store = bench.create().unwrap();
    let fresh = bench.reauthenticate(&mut store).unwrap();
    bench.add(&mut store, fresh).unwrap();
    bench.open_all();
    let calls = bench.world.calls();
    let count = |op| calls.iter().filter(|call| **call == op).count();
    assert_eq!(count("enclave.public_key"), count("enclave.agree"));
}
