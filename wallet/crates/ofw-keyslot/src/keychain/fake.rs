//! An in-memory stand-in for the caller's desktop adapter.

use std::collections::BTreeMap;

use crate::fakes::FakeWorld;
use crate::{DesktopKeystore, Env, FactorEntry, KeyError, Keychain, KeychainNames, StoreId};
use ofw_secret::{watch, Secret};

#[derive(Default)]
pub(crate) struct Items {
    pub(crate) values: BTreeMap<String, Secret>,
    pub(crate) deposited: Vec<(KeychainNames, FactorEntry)>,
    pub(crate) reads: Vec<KeychainNames>,
    pub(crate) deleted: Vec<KeychainNames>,
    pub(crate) reply: Option<Secret>,
    pub(crate) sticky: bool,
    pub(crate) raise_on_list: Option<FakeWorld>,
    pub(crate) fail_write: bool,
    pub(crate) fail_read: bool,
}

impl Items {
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

    fn read(&mut self, names: &KeychainNames) -> Result<Secret, KeyError> {
        self.reads.push(names.clone());
        if self.fail_read {
            return Err(KeyError::Unavailable);
        }
        let mut value = match self.reply.take() {
            Some(secret) => secret,
            None => Secret::from_bytes(
                self.values
                    .get(names.account())
                    .ok_or(KeyError::NotFound)?
                    .as_bytes(),
            ),
        };
        watch::watch(&mut value);
        Ok(value)
    }

    fn delete(&mut self, names: &KeychainNames) -> Result<(), KeyError> {
        self.deleted.push(names.clone());
        if !self.sticky {
            self.values.remove(names.account());
        }
        Ok(())
    }

    fn accounts(&mut self, store: StoreId) -> Result<Vec<String>, KeyError> {
        if let Some(world) = self.raise_on_list.take() {
            world.0.borrow_mut().floor.insert(store, u64::MAX);
        }
        Ok(self.values.keys().cloned().collect())
    }
}
