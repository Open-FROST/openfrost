//! An in-memory stand-in for the caller's desktop adapter.

use std::collections::BTreeMap;

use crate::fakes::FakeWorld;
use crate::{DesktopKeystore, Env, FactorEntry, KeyError, Keychain, KeychainNames};
use ofw_secret::{watch, Secret};

#[derive(Default)]
pub(crate) struct Items {
    pub(crate) outward: Vec<Vec<u8>>,
    pub(crate) values: BTreeMap<String, Secret>,
    pub(crate) deposited: Vec<(KeychainNames, FactorEntry)>,
    pub(crate) reads: Vec<KeychainNames>,
    pub(crate) deleted: Vec<KeychainNames>,
    pub(crate) reply: Option<Secret>,
    pub(crate) sticky: bool,
    pub(crate) fail_write: bool,
    pub(crate) fail_read: bool,
    pub(crate) fail_delete: bool,
    pub(crate) panic_deposit: bool,
    pub(crate) panic_read: bool,
    pub(crate) panic_delete_once: bool,
    pub(crate) before_delete: Option<Box<dyn FnOnce()>>,
}

impl Items {
    fn record_names(&mut self, names: &KeychainNames) {
        self.outward.push(names.account().as_bytes().into());
        self.outward.push(names.application_tag().as_bytes().into());
    }

    pub(crate) fn run<T>(&mut self, world: &FakeWorld, f: impl FnOnce(&mut Env<'_>) -> T) -> T {
        let (mut root, _, mut states, mut floor) = world.handles();
        f(&mut Env {
            root: &mut root,
            keystore: &mut DesktopKeystore(self),
            states: &mut states,
            floor: Some(&mut floor),
        })
    }
}

impl Keychain for Items {
    fn deposit(
        &mut self,
        names: &KeychainNames,
        entry: &FactorEntry,
        secret: &Secret,
    ) -> Result<(), KeyError> {
        self.record_names(names);
        let mut encoded = Vec::new();
        entry.write_to(&mut encoded);
        self.outward.push(encoded);
        assert!(!self.panic_deposit, "deposit unwound");
        self.deposited.push((names.clone(), entry.clone()));
        if self.fail_write || self.values.contains_key(names.account()) {
            return Err(KeyError::Unavailable);
        }
        self.values.insert(
            names.account().into(),
            Secret::from_bytes(secret.as_bytes()),
        );
        Ok(())
    }

    fn read(&mut self, names: &KeychainNames, out: &mut [u8]) -> Result<usize, KeyError> {
        self.record_names(names);
        self.reads.push(names.clone());
        if self.fail_read {
            return Err(KeyError::Unavailable);
        }
        let reply = self.reply.take();
        let value = reply
            .as_ref()
            .or_else(|| self.values.get(names.account()))
            .ok_or(KeyError::NotFound)?;
        if value.len() == out.len() {
            out.copy_from_slice(value.as_bytes());
        }
        assert!(!self.panic_read, "read unwound");
        Ok(value.len())
    }

    fn delete(&mut self, names: &KeychainNames) -> Result<(), KeyError> {
        self.record_names(names);
        self.deleted.push(names.clone());
        if let Some(check) = self.before_delete.take() {
            check();
        }
        assert!(
            !std::mem::take(&mut self.panic_delete_once),
            "delete unwound"
        );
        if self.fail_delete {
            return Err(KeyError::Unavailable);
        }
        if !self.sticky {
            self.values.remove(names.account());
        }
        Ok(())
    }

    fn contains(&mut self, names: &KeychainNames) -> Result<bool, KeyError> {
        self.record_names(names);
        Ok(self.values.contains_key(names.account()))
    }
}

thread_local! {
    static WATCHING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Keep snapshots only for the test that requested them, even if the test unwinds.
pub(super) struct DropChecks;

pub(super) fn watch_drops() -> DropChecks {
    watch::take();
    WATCHING.set(true);
    DropChecks
}

impl Drop for DropChecks {
    fn drop(&mut self) {
        WATCHING.set(false);
        watch::take();
    }
}

pub(crate) fn observe(secret: &mut Secret) {
    if WATCHING.get() {
        watch::watch(secret);
    }
}
