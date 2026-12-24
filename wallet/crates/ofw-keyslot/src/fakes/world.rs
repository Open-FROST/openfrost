//! Durable and volatile state shared by the fake platform handles.

use sha2::{Digest, Sha256};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use super::impls::{FakeFloor, FakeKeystore, FakeStates};
use super::root::FakeRoot;
use crate::keys::{StateKey, StoreId};
use crate::platform::{Env, FloorError, KeyError, KeyRole};

/// Record of one sealed state directory in the fake world.
#[derive(Clone, Debug)]
pub(crate) struct StateDirRecord {
    pub(crate) key_id: [u8; 32],
    pub(crate) mixed_keys: bool,
}

/// External disk, keystore or floor changes injected immediately before one numbered platform call.
#[derive(Clone, Default)]
pub(crate) struct WorldSwap {
    pub(crate) at: usize,
    pub(crate) keyring: Option<Option<Vec<u8>>>,
    pub(crate) state: Option<(String, StateDirRecord)>,
    pub(crate) keystore_entry: Option<(String, ([u8; 32], KeyRole))>,
    pub(crate) floor: Option<(StoreId, u64)>,
}

#[derive(Clone, Default)]
pub(crate) struct WorldInner {
    pub(crate) durable_keyring: Option<Vec<u8>>,
    pub(crate) volatile_keyring: Option<Vec<u8>>,
    pub(crate) durable_temp: Option<Vec<u8>>,
    pub(crate) volatile_temp: Option<Vec<u8>>,
    pub(crate) durable_pending: Option<Vec<u8>>,
    pub(crate) volatile_pending: Option<Vec<u8>>,
    pub(crate) states: BTreeMap<String, StateDirRecord>,
    /// State directories erased since the last root sync, which a power loss brings back.
    pub(crate) erased_unsynced: BTreeMap<String, StateDirRecord>,
    pub(crate) adopted: Option<(u64, [u8; 32])>,
    pub(crate) keystore: BTreeMap<String, ([u8; 32], KeyRole)>,
    pub(crate) voided: BTreeSet<String>,
    pub(crate) wrong_key: BTreeSet<String>,
    pub(crate) sticky_aliases: BTreeSet<String>,
    pub(crate) sticky_states: BTreeSet<String>,
    pub(crate) forced_key_error: Option<KeyError>,
    pub(crate) floor: BTreeMap<StoreId, u64>,
    pub(crate) fail_floor_read: Option<FloorError>,
    pub(crate) fail_floor_raise: Option<FloorError>,
    pub(crate) fail_sync_keyring: bool,
    pub(crate) fail_sync_root: bool,
    pub(crate) fail_erase_state: bool,
    pub(crate) fail_delete_alias: bool,
    /// Makes `Keystore::answer` on `openfrost.bind.` return `Ok(())` without writing `out`.
    pub(crate) noop_binding_answer: bool,
    /// Makes `Keystore::answer` on aliases with this prefix write only this many leading bytes.
    pub(crate) short_answer: Option<(&'static str, usize)>,
    /// Makes `Keystore::answer` write 32 zero bytes for every alias.
    pub(crate) blank_answers: bool,
    pub(crate) calls: Vec<&'static str>,
    pub(crate) answer_calls: Vec<(usize, String)>,
    pub(crate) crash_at: Option<usize>,
    pub(crate) fail_once_at: Option<usize>,
    /// Fails one more numbered call, for paths that need two faults.
    pub(crate) fail_also_at: Option<usize>,
    pub(crate) flip_answer_at: Option<usize>,
    /// Makes `Keystore::create` store the key and then report an error, as an adapter can when a
    /// check after creation fails.
    pub(crate) create_then_fail: bool,
    /// Makes `Root::replace_keyring` perform the rename and then report an I/O error.
    pub(crate) fail_replace_after_rename: bool,
    pub(crate) panic_after_rename: bool,
    pub(crate) panic_sync_root: bool,
    pub(crate) panic_adopt: bool,
    pub(crate) panic_raise: bool,
    /// Makes `Keystore::delete` return `KeyError::NotFound` when the alias is absent.
    pub(crate) not_found_on_absent_delete: bool,
    /// Makes `Keystore::delete` remove any non-sticky alias and still return `KeyError::NotFound`.
    pub(crate) delete_reports_not_found: bool,
    /// Replaces disk, keystore or floor entries right before the numbered call executes.
    pub(crate) swap_at: Option<WorldSwap>,
    /// Every byte string Rust passed outward to the platform layer, for the canary test.
    pub(crate) outward: Vec<Vec<u8>>,
    pub(crate) session: u64,
    key_counter: u64,
}

impl WorldInner {
    pub(crate) fn next_call(&mut self, op: &'static str) -> Result<(), usize> {
        let idx = self.calls.len();
        self.calls.push(op);
        if self.swap_at.as_ref().is_some_and(|swap| swap.at == idx) {
            if let Some(swap) = self.swap_at.take() {
                self.apply_swap(swap);
            }
        }
        if let Some(limit) = self.crash_at {
            if idx >= limit {
                return Err(idx);
            }
        }
        if self.fail_once_at == Some(idx) || self.fail_also_at == Some(idx) {
            return Err(idx);
        }
        Ok(())
    }

    pub(crate) fn apply_swap(&mut self, swap: WorldSwap) {
        if let Some(bytes) = swap.keyring {
            self.volatile_keyring = bytes.clone();
            self.durable_keyring = bytes;
        }
        if let Some((name, rec)) = swap.state {
            self.states.insert(name, rec);
        }
        if let Some((alias, entry)) = swap.keystore_entry {
            self.keystore.insert(alias, entry);
        }
        if let Some((store_id, gen_num)) = swap.floor {
            self.floor.insert(store_id, gen_num);
        }
    }

    pub(super) fn record_outward(&mut self, parts: &[&[u8]]) {
        for part in parts {
            self.outward.push(part.to_vec());
        }
    }

    pub(super) fn key_id(key: &StateKey) -> [u8; 32] {
        Sha256::digest(key.as_bytes()).into()
    }

    pub(super) fn make_hw_key(&mut self, alias: &str) -> [u8; 32] {
        self.key_counter += 1;
        let mut hasher = Sha256::new();
        hasher.update(b"fake-keystore-key:");
        hasher.update(self.key_counter.to_le_bytes());
        hasher.update(alias.as_bytes());
        hasher.finalize().into()
    }
}

/// Shared handle to a fake store world with separate handles for each platform trait.
#[derive(Clone, Default)]
pub(crate) struct FakeWorld(pub(crate) Rc<RefCell<WorldInner>>);

#[allow(dead_code)]
impl FakeWorld {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn snapshot(&self) -> Self {
        Self(Rc::new(RefCell::new(self.0.borrow().clone())))
    }

    pub(crate) fn handles(&self) -> (FakeRoot, FakeKeystore, FakeStates, FakeFloor) {
        (
            FakeRoot(Rc::clone(&self.0)),
            FakeKeystore(Rc::clone(&self.0)),
            FakeStates(Rc::clone(&self.0)),
            FakeFloor(Rc::clone(&self.0)),
        )
    }

    pub(crate) fn with_env<T>(&self, with_floor: bool, f: impl FnOnce(&mut Env<'_>) -> T) -> T {
        let (mut root, mut ks, mut states, mut floor) = self.handles();
        let mut env = Env {
            root: &mut root,
            keystore: &mut ks,
            states: &mut states,
            floor: if with_floor { Some(&mut floor) } else { None },
        };
        f(&mut env)
    }

    pub(crate) fn power_loss(&self) {
        let mut w = self.0.borrow_mut();
        w.volatile_keyring = w.durable_keyring.clone();
        w.volatile_temp = w.durable_temp.clone();
        w.volatile_pending = w.durable_pending.clone();
        let erased = std::mem::take(&mut w.erased_unsynced);
        w.states.extend(erased);
        w.adopted = None;
        w.crash_at = None;
        w.fail_once_at = None;
        w.fail_also_at = None;
        w.swap_at = None;
    }

    pub(crate) fn restart_without_power_loss(&self) {
        let mut w = self.0.borrow_mut();
        w.adopted = None;
        w.crash_at = None;
        w.fail_once_at = None;
        w.fail_also_at = None;
        w.swap_at = None;
    }

    pub(crate) fn set_crash_at(&self, call: Option<usize>) {
        self.0.borrow_mut().crash_at = call;
    }

    pub(crate) fn set_fail_once_at(&self, call: Option<usize>) {
        self.0.borrow_mut().fail_once_at = call;
    }

    pub(crate) fn clear_calls(&self) {
        let mut w = self.0.borrow_mut();
        w.calls.clear();
        w.answer_calls.clear();
    }

    pub(crate) fn answer_calls(&self) -> Vec<(usize, String)> {
        self.0.borrow().answer_calls.clone()
    }

    pub(crate) fn call_count(&self) -> usize {
        self.0.borrow().calls.len()
    }

    pub(crate) fn calls(&self) -> Vec<&'static str> {
        self.0.borrow().calls.clone()
    }

    pub(crate) fn insert_alias(&self, alias: &str, role: KeyRole) {
        let mut w = self.0.borrow_mut();
        let key = w.make_hw_key(alias);
        w.keystore.insert(alias.to_string(), (key, role));
    }

    pub(crate) fn insert_dummy_state(&self, name: &str) {
        self.0.borrow_mut().states.insert(
            name.to_string(),
            StateDirRecord {
                key_id: [0xaa; 32],
                mixed_keys: false,
            },
        );
    }

    pub(crate) fn void_alias(&self, alias: &str) {
        self.0.borrow_mut().voided.insert(alias.to_string());
    }

    pub(crate) fn set_wrong_key(&self, alias: &str, wrong: bool) {
        let mut w = self.0.borrow_mut();
        if wrong {
            w.wrong_key.insert(alias.to_string());
        } else {
            w.wrong_key.remove(alias);
        }
    }

    pub(crate) fn force_key_error(&self, err: Option<KeyError>) {
        self.0.borrow_mut().forced_key_error = err;
    }

    pub(crate) fn set_flip_answer_at(&self, call: Option<usize>) {
        self.0.borrow_mut().flip_answer_at = call;
    }

    pub(crate) fn set_fail_floor_read(&self, err: Option<FloorError>) {
        self.0.borrow_mut().fail_floor_read = err;
    }

    pub(crate) fn set_fail_floor_raise(&self, err: Option<FloorError>) {
        self.0.borrow_mut().fail_floor_raise = err;
    }

    pub(crate) fn set_swap_keyring_at(&self, swap: Option<(usize, Option<Vec<u8>>)>) {
        self.0.borrow_mut().swap_at = swap.map(|(at, bytes)| WorldSwap {
            at,
            keyring: Some(bytes),
            ..Default::default()
        });
    }

    pub(crate) fn set_swap_at(&self, swap: Option<WorldSwap>) {
        self.0.borrow_mut().swap_at = swap;
    }
}
