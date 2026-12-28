//! Tests for `Store::forget_pending_record`, 64-entry backlog cap and `erase_enclave_keys`.

use super::tests_settle::{create_desktop_touch_and_pwd, pwd};
use crate::fakes::{FakeRoot, FakeWorld, ScriptedEntropy};
use crate::hardware::fake::{Devices, TOUCH};
use crate::*;

struct DefaultPendingRoot(FakeRoot);

impl Root for DefaultPendingRoot {
    fn read_keyring(&mut self) -> Result<Option<Vec<u8>>, IoError> {
        self.0.read_keyring()
    }
    fn write_temp(&mut self, bytes: &[u8]) -> Result<(), IoError> {
        self.0.write_temp(bytes)
    }
    fn replace_keyring(&mut self) -> Result<(), IoError> {
        self.0.replace_keyring()
    }
    fn sync_root(&mut self) -> Result<(), IoError> {
        self.0.sync_root()
    }
    fn sync_keyring(&mut self) -> Result<(), IoError> {
        self.0.sync_keyring()
    }
    fn delete_temp(&mut self) -> Result<(), IoError> {
        self.0.delete_temp()
    }
    fn states(&mut self) -> Result<Vec<String>, IoError> {
        self.0.states()
    }
    fn erase_state(&mut self, name: &str) -> Result<(), IoError> {
        self.0.erase_state(name)
    }
    fn set_session(&mut self, session: u64) {
        self.0.set_session(session)
    }
    fn session(&self) -> u64 {
        self.0.session()
    }
}

#[test]
fn default_root_refuses_touch_id_before_enclave_call() {
    let (mut dev, world, mut rng) = (Devices::default(), FakeWorld::new(), ScriptedEntropy::new());
    let (root, mut base, mut states, mut floor) = world.handles();
    let mut root = DefaultPendingRoot(root);
    let mut keys = HardwareKeystore {
        base: &mut base,
        enclave: Some(&mut dev.chip),
        security_key: Some(&mut dev.fido),
    };
    let mut env = Env {
        root: &mut root,
        keystore: &mut keys,
        states: &mut states,
        floor: Some(&mut floor),
    };
    let slot = NewSlot { factors: &[TOUCH] };
    let err = Store::create(&mut env, &mut rng, Platform::Desktop, &slot).unwrap_err();
    assert!(
        matches!(err, ChangeError::NotCommitted(ChangeCause::Io(e)) if e.op() == "write_pending")
    );
    assert_eq!(dev.chip.create_calls, 0);
    assert!(dev.chip.keys.is_empty());
}

fn full_desktop_record(store: StoreId) -> Vec<u8> {
    let entries: Vec<_> = (0..MAX_PENDING_ENTRIES as u8)
        .map(|i| {
            let tag = format!(
                "org.openfrost.wallet.ks.{}.{:02x}{}.{:02x}{}",
                store.to_hex(),
                i,
                "aa".repeat(15),
                i,
                "bb".repeat(7)
            );
            PendingEntry::created(tag)
        })
        .collect();
    PendingRecord::new(Platform::Desktop, store, PendingOrigin::Change, entries)
        .unwrap()
        .to_bytes()
}

#[test]
fn backlog_cap_refuses_change_before_creating_keys() {
    let (mut dev, world, mut rng) = (Devices::default(), FakeWorld::new(), ScriptedEntropy::new());
    let p = pwd(b"desktop-backlog1");
    let (mut store, slot_a, _) = create_desktop_touch_and_pwd(&mut dev, &world, &mut rng, &p);
    let inputs = Inputs { password: Some(&p) };
    world.0.borrow_mut().volatile_pending = Some(full_desktop_record(store.store_id()));
    let before = dev.chip.create_calls;
    let fresh = dev
        .run(&world, |e| store.reauthenticate(e, slot_a, &inputs))
        .unwrap();
    let slot = NewSlot { factors: &[TOUCH] };
    assert_eq!(
        dev.run(&world, |e| store.add(e, &mut rng, fresh, &slot)),
        Err(ChangeError::NotCommitted(ChangeCause::PendingBacklog))
    );
    assert_eq!(dev.chip.create_calls, before);
}

#[test]
fn forget_pending_record_deletes_invalid_only_and_refuses_valid() {
    let (mut dev, world, mut rng) = (Devices::default(), FakeWorld::new(), ScriptedEntropy::new());
    let p = pwd(b"desktop-forget-1");
    let (mut store, slot_a, _) = create_desktop_touch_and_pwd(&mut dev, &world, &mut rng, &p);
    let inputs = Inputs { password: Some(&p) };
    world.0.borrow_mut().volatile_pending = Some(full_desktop_record(store.store_id()));
    let fresh = dev
        .run(&world, |e| store.reauthenticate(e, slot_a, &inputs))
        .unwrap();
    assert_eq!(
        dev.run(&world, |e| store.forget_pending_record(e, fresh)),
        Err(ChangeError::NotCommitted(ChangeCause::ValidPendingRecord))
    );
    world.0.borrow_mut().volatile_pending = Some(b"broken".to_vec());
    let fresh = dev
        .run(&world, |e| store.reauthenticate(e, slot_a, &inputs))
        .unwrap();
    let slot = NewSlot { factors: &[TOUCH] };
    assert_eq!(
        dev.run(&world, |e| store.add(e, &mut rng, fresh, &slot)),
        Err(ChangeError::NotCommitted(ChangeCause::PendingRecord))
    );
    let fresh = dev
        .run(&world, |e| store.reauthenticate(e, slot_a, &inputs))
        .unwrap();
    dev.run(&world, |e| store.forget_pending_record(e, fresh))
        .unwrap();
    assert!(world.0.borrow().volatile_pending.is_none());
}

#[test]
fn erase_enclave_keys_deletes_live_pending_and_invalid_and_is_idempotent() {
    let (mut dev, world, mut rng) = (Devices::default(), FakeWorld::new(), ScriptedEntropy::new());
    let p = pwd(b"desktop-erase-01");
    let (store, _, _) = create_desktop_touch_and_pwd(&mut dev, &world, &mut rng, &p);
    let extra = format!(
        "org.openfrost.wallet.ks.{}.{}.{}",
        store.store_id().to_hex(),
        "cc".repeat(16),
        "dd".repeat(8)
    );
    dev.chip.create(&extra, EnclaveRole::TouchId).unwrap();
    let rec = PendingRecord::new(
        Platform::Desktop,
        store.store_id(),
        PendingOrigin::Change,
        vec![PendingEntry::created(extra)],
    )
    .unwrap();
    world.0.borrow_mut().volatile_pending = Some(rec.to_bytes());
    dev.run(&world, |e| erase_enclave_keys(e, Platform::Desktop))
        .unwrap();
    assert!(dev.chip.keys.is_empty());
    assert!(world.0.borrow().volatile_pending.is_none());
    world.0.borrow_mut().volatile_pending = Some(b"corrupt-on-resume".to_vec());
    dev.run(&world, |e| erase_enclave_keys(e, Platform::Desktop))
        .unwrap();
    assert!(world.0.borrow().volatile_pending.is_none());
}

#[cfg(feature = "mac-signer")]
#[test]
fn erase_enclave_keys_clears_mac_binding_and_touch_id_keys() {
    let (mut dev, world, mut rng) = (Devices::default(), FakeWorld::new(), ScriptedEntropy::new());
    let slot = NewSlot { factors: &[TOUCH] };
    let _store = dev
        .run(&world, |e| {
            Store::create(e, &mut rng, Platform::MacSigner, &slot)
        })
        .unwrap();
    assert_eq!(dev.chip.keys.len(), 2);
    dev.run(&world, |e| erase_enclave_keys(e, Platform::MacSigner))
        .unwrap();
    assert!(dev.chip.keys.is_empty());
    assert!(world.0.borrow().volatile_pending.is_none());
    dev.run(&world, |e| erase_enclave_keys(e, Platform::MacSigner))
        .unwrap();
}
