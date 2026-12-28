//! `erase_enclave_keys` deletes a key only when a readable keyring proves which store it erases.

use super::tests_settle::{pwd, single_created_bytes};
use crate::fakes::{FakeWorld, ScriptedEntropy};
use crate::hardware::fake::{Devices, SECURITY, TOUCH};
use crate::*;

const PLATFORMS: &[Platform] = &[
    Platform::Desktop,
    #[cfg(feature = "mac-signer")]
    Platform::MacSigner,
];
const FOREIGN: StoreId = StoreId::new([0xfe; 16]);

/// A root whose store has one Touch ID slot, and one more key of a foreign store in the Enclave.
struct Rig {
    dev: Devices,
    world: FakeWorld,
    rng: ScriptedEntropy,
    platform: Platform,
    store: StoreId,
}

impl Rig {
    fn new(platform: Platform) -> Self {
        let mut rig = Self {
            dev: Devices::default(),
            world: FakeWorld::new(),
            rng: ScriptedEntropy::new(),
            platform,
            store: FOREIGN,
        };
        rig.store = rig.create(&[TOUCH]).unwrap().store_id();
        let foreign = rig.tag(FOREIGN);
        rig.dev.chip.create(&foreign, EnclaveRole::TouchId).unwrap();
        rig
    }

    fn create(&mut self, factors: &[NewFactor<'_>]) -> Result<Store, ChangeError> {
        let (rng, platform, slot) = (&mut self.rng, self.platform, NewSlot { factors });
        self.dev
            .run(&self.world, |e| Store::create(e, rng, platform, &slot))
    }

    fn erase(&mut self) -> Result<(), CleanupError> {
        let platform = self.platform;
        self.dev
            .run(&self.world, |e| erase_enclave_keys(e, platform))
    }

    /// The Touch ID tag of the only key of `store`, or a fresh one when it has none.
    fn tag(&self, store: StoreId) -> String {
        let id = format!(".ks.{}.", store.to_hex());
        let held = self.dev.chip.keys.keys().find(|tag| tag.contains(&id));
        held.cloned().unwrap_or_else(|| {
            let app = match self.platform {
                Platform::Desktop => "wallet",
                _ => "signer",
            };
            format!(
                "org.openfrost.{app}{id}{}.{}",
                "11".repeat(16),
                "22".repeat(8)
            )
        })
    }

    fn put_keyring(&self, bytes: Option<Vec<u8>>) {
        let mut w = self.world.0.borrow_mut();
        (w.volatile_keyring, w.durable_keyring) = (bytes.clone(), bytes);
    }

    fn put_record_of(&self, store: StoreId) {
        let origin = PendingOrigin::Create;
        let raw = single_created_bytes(self.platform, store, origin, &self.tag(store));
        let mut w = self.world.0.borrow_mut();
        (w.volatile_pending, w.durable_pending) = (Some(raw.clone()), Some(raw));
    }

    fn held(&self) -> Vec<String> {
        self.dev.chip.keys.keys().cloned().collect()
    }

    fn assert_no_record(&self) {
        let w = self.world.0.borrow();
        assert_eq!((&w.volatile_pending, &w.durable_pending), (&None, &None));
    }

    /// Erases twice. No Enclave key may go, and the record must.
    fn assert_erase_keeps_every_key(&mut self) {
        let before = self.held();
        for _ in 0..2 {
            self.erase().unwrap();
            assert_eq!(self.held(), before, "{:?}", self.platform);
            assert!(self.dev.chip.delete_calls.is_empty());
            self.assert_no_record();
        }
    }

    fn assert_create_follows(&mut self, factor: NewFactor<'static>) {
        let before = self.held();
        self.put_keyring(None);
        self.create(&[factor]).unwrap();
        assert!(before
            .iter()
            .all(|tag| self.dev.chip.keys.contains_key(tag)));
        self.assert_no_record();
    }
}

#[test]
fn erase_without_a_keyring_keeps_the_keys_of_a_foreign_record() {
    for &platform in PLATFORMS {
        let mut rig = Rig::new(platform);
        rig.put_keyring(None);
        rig.put_record_of(FOREIGN);
        rig.assert_erase_keeps_every_key();
        rig.assert_create_follows(TOUCH);
    }
}

#[test]
fn erase_without_a_keyring_keeps_the_keys_of_the_same_store() {
    for &platform in PLATFORMS {
        let mut rig = Rig::new(platform);
        rig.put_keyring(None);
        rig.put_record_of(rig.store);
        rig.assert_erase_keeps_every_key();
        rig.assert_create_follows(TOUCH);
    }
}

#[test]
fn erase_with_an_unparseable_keyring_keeps_every_key() {
    for &platform in PLATFORMS {
        let mut rig = Rig::new(platform);
        rig.put_keyring(Some(b"not a keyring".to_vec()));
        rig.put_record_of(rig.store);
        rig.assert_erase_keeps_every_key();
        rig.assert_create_follows(TOUCH);
    }
}

#[test]
fn erase_without_a_keyring_needs_no_enclave_adapter() {
    for &platform in PLATFORMS {
        let mut rig = Rig::new(platform);
        rig.put_keyring(None);
        rig.put_record_of(rig.store);
        rig.dev.no_enclave = true;
        rig.assert_erase_keeps_every_key();
        // The Mac signer's own binding key always needs the adapter.
        rig.dev.no_enclave = platform == Platform::Desktop;
        rig.assert_create_follows(SECURITY);
    }
}

#[test]
fn erase_with_a_keyring_keeps_the_keys_of_a_foreign_record() {
    for &platform in PLATFORMS {
        let mut rig = Rig::new(platform);
        rig.put_record_of(FOREIGN);
        for _ in 0..2 {
            rig.erase().unwrap();
            assert_eq!(rig.held(), [rig.tag(FOREIGN)]);
            rig.assert_no_record();
        }
        rig.assert_create_follows(TOUCH);
    }
}

#[test]
fn erase_changes_nothing_when_the_keyring_read_fails() {
    for &platform in PLATFORMS {
        let mut rig = Rig::new(platform);
        rig.put_record_of(rig.store);
        let (before, record) = (rig.held(), rig.world.0.borrow().durable_pending.clone());
        rig.world.clear_calls();
        rig.world.set_fail_once_at(Some(0));
        let err = rig.erase().unwrap_err();
        assert!(matches!(err, CleanupError::Io(e) if e.op() == "read_keyring"));
        assert_eq!(rig.held(), before);
        assert_eq!(rig.world.0.borrow().durable_pending, record);
    }
}

/// An invalid record stops only a change that writes the record. These two write none.
#[test]
fn a_password_add_or_monthly_rekey_over_an_invalid_record_commits_and_then_locks() {
    check_unrecorded_change(false);
    check_unrecorded_change(true);
}

fn check_unrecorded_change(monthly: bool) {
    let mut rig = Rig::new(Platform::Desktop);
    let p = pwd(b"invalid-record-1");
    let factors = [NewFactor::Password {
        typed: &p,
        retyped: &p,
    }];
    rig.put_keyring(None);
    let mut store = rig.create(&factors).unwrap();
    rig.world.0.borrow_mut().volatile_pending = Some(b"broken".to_vec());
    let fresh = Fresh::new(store.store_id(), store.generation());
    let (rng, slot) = (&mut rig.rng, NewSlot { factors: &factors });
    let err = rig
        .dev
        .run(&rig.world, |e| match monthly {
            true => store.rekey(e, rng, Rekey::Monthly),
            false => store.add(e, rng, fresh, &slot).map(|_| ()),
        })
        .unwrap_err();
    assert_eq!(err, ChangeError::Cleanup(CleanupIssue::PendingRecord));
    assert!(store.is_locked());
    let on_disk = rig.world.0.borrow().durable_keyring.clone().unwrap();
    let keyring = Keyring::parse(&on_disk, Platform::Desktop).unwrap();
    assert_eq!(keyring.header().generation, 2);
    assert_eq!(keyring.slots().len(), if monthly { 1 } else { 2 });
}
