//! Fault-injecting keychain wrapper that lets storage tests fail, drop or replace single calls.

#![forbid(unsafe_code)]

use std::cell::RefCell;

use ofw_secret::Secret;

use crate::keychain::{KeychainBackend, KeychainDomain, MemoryKeychain};
use crate::KeychainError;

/// One keychain call that a hook can inspect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Op {
    Get,
    Set,
    Delete,
    List,
}

/// What a hook does to one keychain call.
pub(crate) enum Fault {
    /// Runs the call against the inner [`MemoryKeychain`].
    Pass,
    /// Returns this error without touching the inner keychain.
    Fail(KeychainError),
}

type Hook = Box<dyn FnMut(Op, KeychainDomain, &str) -> Fault>;

/// A [`MemoryKeychain`] whose calls first go through a test hook.
pub(crate) struct FaultyKeychain {
    pub(crate) inner: MemoryKeychain,
    hook: RefCell<Hook>,
}

impl FaultyKeychain {
    /// Wraps `inner` so that `hook` decides the fate of every call.
    pub(crate) fn new(
        inner: MemoryKeychain,
        hook: impl FnMut(Op, KeychainDomain, &str) -> Fault + 'static,
    ) -> Self {
        Self {
            inner,
            hook: RefCell::new(Box::new(hook)),
        }
    }

    fn decide(&self, op: Op, domain: KeychainDomain, account: &str) -> Fault {
        (self.hook.borrow_mut())(op, domain, account)
    }
}

impl KeychainBackend for FaultyKeychain {
    fn get(&self, domain: KeychainDomain, account: &str) -> Result<Option<Secret>, KeychainError> {
        match self.decide(Op::Get, domain, account) {
            Fault::Fail(err) => Err(err),
            Fault::Pass => self.inner.get(domain, account),
        }
    }

    fn set(
        &mut self,
        domain: KeychainDomain,
        account: &str,
        value: &[u8],
    ) -> Result<(), KeychainError> {
        match self.decide(Op::Set, domain, account) {
            Fault::Fail(err) => Err(err),
            Fault::Pass => self.inner.set(domain, account, value),
        }
    }

    fn delete(&mut self, domain: KeychainDomain, account: &str) -> Result<(), KeychainError> {
        match self.decide(Op::Delete, domain, account) {
            Fault::Fail(err) => Err(err),
            Fault::Pass => self.inner.delete(domain, account),
        }
    }

    fn list_accounts(&self, domain: KeychainDomain) -> Result<Vec<String>, KeychainError> {
        match self.decide(Op::List, domain, "") {
            Fault::Fail(err) => Err(err),
            Fault::Pass => self.inner.list_accounts(domain),
        }
    }
}
