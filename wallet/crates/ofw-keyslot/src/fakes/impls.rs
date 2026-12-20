//! Trait implementations backed by [`WorldInner`].

use ofw_secret::Secret;
use std::cell::RefCell;
use std::io;
use std::rc::Rc;

use super::world::{StateDirRecord, WorldInner};
use crate::format::MAX_KEYRING_LEN;
use crate::keys::{StateKey, StoreId};
use crate::platform::{
    state_dir_name, FloorError, IoError, KeyError, KeyRole, Keystore, Root, StateError, States,
    VersionFloor,
};

pub(crate) struct FakeRoot(pub(super) Rc<RefCell<WorldInner>>);
pub(crate) struct FakeKeystore(pub(super) Rc<RefCell<WorldInner>>);
pub(crate) struct FakeStates(pub(super) Rc<RefCell<WorldInner>>);
pub(crate) struct FakeFloor(pub(super) Rc<RefCell<WorldInner>>);

impl Root for FakeRoot {
    fn read_keyring(&mut self) -> Result<Option<Vec<u8>>, IoError> {
        let mut w = self.0.borrow_mut();
        w.next_call("root.read_keyring")
            .map_err(|_| IoError::new("read_keyring", io::ErrorKind::Other))?;
        Ok(w.volatile_keyring.as_ref().map(|bytes| {
            let cap = bytes.len().min(MAX_KEYRING_LEN + 1);
            bytes[..cap].to_vec()
        }))
    }

    fn write_temp(&mut self, bytes: &[u8]) -> Result<(), IoError> {
        let mut w = self.0.borrow_mut();
        w.next_call("root.write_temp")
            .map_err(|_| IoError::new("write_temp", io::ErrorKind::Other))?;
        w.record_outward(&[bytes]);
        w.volatile_temp = Some(bytes.to_vec());
        w.durable_temp = Some(bytes.to_vec());
        Ok(())
    }

    fn replace_keyring(&mut self) -> Result<(), IoError> {
        let mut w = self.0.borrow_mut();
        w.next_call("root.replace_keyring")
            .map_err(|_| IoError::new("replace_keyring", io::ErrorKind::Other))?;
        let temp = w
            .volatile_temp
            .take()
            .ok_or_else(|| IoError::new("replace_keyring", io::ErrorKind::NotFound))?;
        w.volatile_keyring = Some(temp);
        assert!(!w.panic_after_rename, "rename unwound");
        if w.fail_replace_after_rename {
            return Err(IoError::new("replace_keyring", io::ErrorKind::Other));
        }
        Ok(())
    }

    fn sync_root(&mut self) -> Result<(), IoError> {
        let mut w = self.0.borrow_mut();
        w.next_call("root.sync_root")
            .map_err(|_| IoError::new("sync_root", io::ErrorKind::Other))?;
        assert!(!w.panic_sync_root, "sync_root unwound");
        if w.fail_sync_root {
            return Err(IoError::new("sync_root", io::ErrorKind::Other));
        }
        w.durable_keyring = w.volatile_keyring.clone();
        w.durable_temp = w.volatile_temp.clone();
        w.erased_unsynced.clear();
        Ok(())
    }

    fn sync_keyring(&mut self) -> Result<(), IoError> {
        let mut w = self.0.borrow_mut();
        w.next_call("root.sync_keyring")
            .map_err(|_| IoError::new("sync_keyring", io::ErrorKind::Other))?;
        if w.fail_sync_keyring {
            return Err(IoError::new("sync_keyring", io::ErrorKind::Other));
        }
        if w.volatile_keyring.is_none() {
            return Err(IoError::new("sync_keyring", io::ErrorKind::NotFound));
        }
        Ok(())
    }

    fn delete_temp(&mut self) -> Result<(), IoError> {
        let mut w = self.0.borrow_mut();
        w.next_call("root.delete_temp")
            .map_err(|_| IoError::new("delete_temp", io::ErrorKind::Other))?;
        w.volatile_temp = None;
        Ok(())
    }

    fn states(&mut self) -> Result<Vec<String>, IoError> {
        let mut w = self.0.borrow_mut();
        w.next_call("root.states")
            .map_err(|_| IoError::new("states", io::ErrorKind::Other))?;
        Ok(w.states.keys().cloned().collect())
    }

    fn erase_state(&mut self, name: &str) -> Result<(), IoError> {
        let mut w = self.0.borrow_mut();
        w.next_call("root.erase_state")
            .map_err(|_| IoError::new("erase_state", io::ErrorKind::Other))?;
        w.record_outward(&[name.as_bytes()]);
        if w.fail_erase_state {
            return Err(IoError::new("erase_state", io::ErrorKind::PermissionDenied));
        }
        if !w.sticky_states.contains(name) {
            // The removal lasts through a power loss only after the root directory syncs.
            if let Some(record) = w.states.remove(name) {
                w.erased_unsynced.insert(name.to_string(), record);
            }
        }
        Ok(())
    }

    fn set_session(&mut self, session: u64) {
        self.0.borrow_mut().session = session;
    }

    fn session(&self) -> u64 {
        self.0.borrow().session
    }
}

impl WorldInner {
    fn answer_bytes(
        &self,
        alias: &str,
        message: &[u8],
        call_idx: usize,
    ) -> Result<Secret, KeyError> {
        let (key, _) = self.keystore.get(alias).ok_or(KeyError::NotFound)?;
        let mut key = Secret::from_bytes(key);
        if self.wrong_key.contains(alias) || self.flip_answer_at == Some(call_idx) {
            key.as_mut_bytes()[0] ^= 0xff;
        }
        let mut bytes = super::hmac_answer(key.as_bytes(), message);
        if self.blank_answers {
            bytes.as_mut_bytes().fill(0);
        }
        Ok(bytes)
    }
}

impl Keystore for FakeKeystore {
    fn create(&mut self, alias: &str, role: KeyRole) -> Result<(), KeyError> {
        let mut w = self.0.borrow_mut();
        w.next_call("keystore.create")
            .map_err(|_| KeyError::Unavailable)?;
        w.record_outward(&[alias.as_bytes()]);
        if let Some(err) = w.forced_key_error {
            return Err(err);
        }
        let key = w.make_hw_key(alias);
        w.keystore.insert(alias.to_string(), (key, role));
        if w.create_then_fail {
            return Err(KeyError::Unavailable);
        }
        Ok(())
    }

    fn answer(&mut self, alias: &str, message: &[u8], out: &mut [u8]) -> Result<(), KeyError> {
        let mut w = self.0.borrow_mut();
        let call_idx = w.calls.len();
        w.next_call("keystore.answer")
            .map_err(|_| KeyError::Unavailable)?;
        w.answer_calls.push((call_idx, alias.to_string()));
        w.record_outward(&[alias.as_bytes(), message]);
        if let Some(err) = w.forced_key_error {
            return Err(err);
        }
        if w.voided.contains(alias) {
            return Err(KeyError::Voided);
        }
        if w.noop_binding_answer && alias.starts_with("openfrost.bind.") {
            return Ok(());
        }
        let bytes = w.answer_bytes(alias, message, call_idx)?;
        let len = match w.short_answer {
            Some((prefix, len)) if alias.starts_with(prefix) => len,
            _ => out.len(),
        };
        out[..len].copy_from_slice(&bytes.as_bytes()[..len]);
        Ok(())
    }

    fn delete(&mut self, alias: &str) -> Result<(), KeyError> {
        let mut w = self.0.borrow_mut();
        w.next_call("keystore.delete")
            .map_err(|_| KeyError::Unavailable)?;
        w.record_outward(&[alias.as_bytes()]);
        if let Some(err) = w.forced_key_error {
            return Err(err);
        }
        if w.fail_delete_alias {
            return Err(KeyError::Unavailable);
        }
        let existed = w.keystore.contains_key(alias);
        if !w.sticky_aliases.contains(alias) {
            w.keystore.remove(alias);
        }
        if w.delete_reports_not_found || (!existed && w.not_found_on_absent_delete) {
            return Err(KeyError::NotFound);
        }
        Ok(())
    }

    fn aliases(&mut self) -> Result<Vec<String>, KeyError> {
        let mut w = self.0.borrow_mut();
        w.next_call("keystore.aliases")
            .map_err(|_| KeyError::Unavailable)?;
        if let Some(err) = w.forced_key_error {
            return Err(err);
        }
        Ok(w.keystore
            .keys()
            .filter(|name| name.starts_with("openfrost."))
            .cloned()
            .collect())
    }
}

impl States for FakeStates {
    fn write(&mut self, state_gen: u64, key: &StateKey) -> Result<(), StateError> {
        let mut w = self.0.borrow_mut();
        w.next_call("states.write").map_err(|_| StateError::Io)?;
        let name = state_dir_name(state_gen);
        let key_id = WorldInner::key_id(key);
        let mixed = w
            .states
            .get(&name)
            .is_some_and(|existing| existing.key_id != key_id);
        w.states.insert(
            name,
            StateDirRecord {
                key_id,
                mixed_keys: mixed,
            },
        );
        Ok(())
    }

    fn check(&mut self, state_gen: u64, key: &StateKey) -> Result<(), StateError> {
        let mut w = self.0.borrow_mut();
        w.next_call("states.check").map_err(|_| StateError::Io)?;
        let name = state_dir_name(state_gen);
        let key_id = WorldInner::key_id(key);
        match w.states.get(&name) {
            Some(rec) if rec.key_id == key_id && !rec.mixed_keys => Ok(()),
            _ => Err(StateError::Corrupt),
        }
    }

    fn adopt(&mut self, state_gen: u64, key: &StateKey) -> Result<(), StateError> {
        let mut w = self.0.borrow_mut();
        w.next_call("states.adopt").map_err(|_| StateError::Io)?;
        assert!(!w.panic_adopt, "adopt unwound");
        let name = state_dir_name(state_gen);
        let key_id = WorldInner::key_id(key);
        match w.states.get(&name) {
            Some(rec) if rec.key_id == key_id && !rec.mixed_keys => {
                w.adopted = Some((state_gen, key_id));
                Ok(())
            }
            _ => Err(StateError::Corrupt),
        }
    }
}

impl VersionFloor for FakeFloor {
    fn read(&mut self, store: &StoreId) -> Result<Option<u64>, FloorError> {
        let mut w = self.0.borrow_mut();
        w.next_call("floor.read").map_err(|_| FloorError::Io)?;
        w.record_outward(&[store.as_bytes()]);
        if let Some(err) = w.fail_floor_read {
            return Err(err);
        }
        Ok(w.floor.get(store).copied())
    }

    fn raise(&mut self, store: &StoreId, generation: u64) -> Result<(), FloorError> {
        let mut w = self.0.borrow_mut();
        w.next_call("floor.raise").map_err(|_| FloorError::Io)?;
        assert!(!w.panic_raise, "raise unwound");
        w.record_outward(&[store.as_bytes(), &generation.to_le_bytes()]);
        if let Some(err) = w.fail_floor_raise {
            return Err(err);
        }
        let floor = w.floor.entry(*store).or_insert(0);
        *floor = (*floor).max(generation);
        Ok(())
    }
}
