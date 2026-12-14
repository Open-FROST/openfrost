//! The crash harness's keychain names every call by the call's kind and the kind of its item.

#![forbid(unsafe_code)]

use ofw_secret::Secret;

use crate::keychain::{KeychainBackend, KeychainDomain, MemoryKeychain};
use crate::tests_crash_support::orphan_of;
use crate::KeychainError;

/// Names each keychain call by its kind and by the kind of item that it touches.
const GETS: [&str; 5] = [
    "kc.get.floor",
    "kc.get.dirs",
    "kc.get.pwslot",
    "kc.get.staging",
    "kc.get.other",
];
const SETS: [&str; 5] = [
    "kc.set.floor",
    "kc.set.dirs",
    "kc.set.pwslot",
    "kc.set.staging",
    "kc.set.other",
];
const DELETES: [&str; 5] = [
    "kc.delete.floor",
    "kc.delete.dirs",
    "kc.delete.pwslot",
    "kc.delete.staging",
    "kc.delete.other",
];
const LISTS: [&str; 5] = [
    "kc.list.floor",
    "kc.list.dirs",
    "kc.list.unlock",
    "kc.list.unlock",
    "kc.list.unlock",
];
const HAS: [&str; 5] = [
    "kc.has.floor",
    "kc.has.dirs",
    "kc.has.pwslot",
    "kc.has.staging",
    "kc.has.other",
];

/// Looks up the name of one keychain call.
fn call_name(call: usize, domain: KeychainDomain, account: &str) -> &'static str {
    let kind = match domain {
        KeychainDomain::VersionFloor => 0,
        KeychainDomain::Directories => 1,
        _ if account.starts_with("pwslot.") => 2,
        _ if account.starts_with("staging.") => 3,
        _ => 4,
    };
    [GETS, SETS, DELETES, LISTS, HAS][call][kind]
}

/// Wraps a [`MemoryKeychain`] so that every call first passes the thread's fault plan.
pub(crate) struct PlannedKeychain {
    pub(crate) inner: MemoryKeychain,
    /// Fails every floor read, so that `Store::create` fails before its commit.
    pub(crate) unreadable_floor: bool,
    /// Adds an orphaned item of the same store next to each new `pwslot` item, without a
    /// numbered call. A rollback then must delete an orphan.
    pub(crate) seed_orphan: bool,
}

fn keychain_point(call: usize, domain: KeychainDomain, account: &str) -> Result<(), KeychainError> {
    crate::fault::point(call_name(call, domain, account)).map_err(|_| KeychainError::AuthFailed)
}

impl KeychainBackend for PlannedKeychain {
    fn get(&self, domain: KeychainDomain, account: &str) -> Result<Option<Secret>, KeychainError> {
        keychain_point(0, domain, account)?;
        if self.unreadable_floor && domain == KeychainDomain::VersionFloor {
            return Err(KeychainError::AuthFailed);
        }
        self.inner.get(domain, account)
    }

    fn set(&mut self, domain: KeychainDomain, acct: &str, val: &[u8]) -> Result<(), KeychainError> {
        keychain_point(1, domain, acct)?;
        if self.seed_orphan && acct.starts_with("pwslot.") {
            self.inner.set(domain, &orphan_of(acct), &[0x66; 32])?;
        }
        self.inner.set(domain, acct, val)
    }

    fn delete(&mut self, domain: KeychainDomain, account: &str) -> Result<(), KeychainError> {
        keychain_point(2, domain, account)?;
        self.inner.delete(domain, account)
    }

    fn contains(&self, domain: KeychainDomain, account: &str) -> Result<bool, KeychainError> {
        keychain_point(4, domain, account)?;
        self.inner.contains(domain, account)
    }

    fn list_accounts(&self, domain: KeychainDomain) -> Result<Vec<String>, KeychainError> {
        keychain_point(3, domain, "")?;
        self.inner.list_accounts(domain)
    }
}
