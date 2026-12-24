//! Fake `Root` implementation with power-loss modeling and numbered crash points.

use std::cell::RefCell;
use std::io;
use std::rc::Rc;

use super::world::WorldInner;
use crate::format::MAX_KEYRING_LEN;
use crate::pending::MAX_PENDING_LEN;
use crate::platform::{IoError, Root};

pub(crate) struct FakeRoot(pub(super) Rc<RefCell<WorldInner>>);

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
        w.durable_pending = w.volatile_pending.clone();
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

    fn read_pending(&mut self) -> Result<Option<Vec<u8>>, IoError> {
        let mut w = self.0.borrow_mut();
        w.next_call("root.read_pending")
            .map_err(|_| IoError::new("read_pending", io::ErrorKind::Other))?;
        Ok(w.volatile_pending.as_ref().map(|bytes| {
            let cap = bytes.len().min(MAX_PENDING_LEN + 1);
            bytes[..cap].to_vec()
        }))
    }

    fn write_pending(&mut self, bytes: &[u8]) -> Result<(), IoError> {
        let mut w = self.0.borrow_mut();
        w.next_call("root.write_pending")
            .map_err(|_| IoError::new("write_pending", io::ErrorKind::Other))?;
        w.record_outward(&[bytes]);
        w.volatile_pending = Some(bytes.to_vec());
        // A rename counts as durable only after the root directory syncs.
        w.next_call("root.write_pending_sync")
            .map_err(|_| IoError::new("write_pending", io::ErrorKind::Other))?;
        w.durable_pending = w.volatile_pending.clone();
        Ok(())
    }

    fn delete_pending(&mut self) -> Result<(), IoError> {
        let mut w = self.0.borrow_mut();
        w.next_call("root.delete_pending")
            .map_err(|_| IoError::new("delete_pending", io::ErrorKind::Other))?;
        w.volatile_pending = None;
        w.next_call("root.delete_pending_sync")
            .map_err(|_| IoError::new("delete_pending", io::ErrorKind::Other))?;
        w.durable_pending = None;
        Ok(())
    }
}
