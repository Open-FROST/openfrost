//! Tests for a floor item that another copy changes while this copy opens. The open's last floor
//! check refuses a missing floor without the user's consent, and raises a lower floor again.

#![forbid(unsafe_code)]

use std::cell::{Cell, RefCell};

use ofw_keyslot::MissingFloor;
use ofw_secret::Secret;

use crate::keychain::{floor_account, KeychainBackend, KeychainDomain, MemoryKeychain};
use crate::tests_lifecycle::{TestDir, T0};
use crate::unlock::CreateAuth;
use crate::wallet_create::create_wallet;
use crate::wallet_dir::open_with_keychain;
use crate::{KeychainError, StorageError};

const FLOOR: KeychainDomain = KeychainDomain::VersionFloor;

/// Changes the floor item right before a floor read, in place of another copy of the store. The
/// hook gets the read's number, counted from 1.
type OtherCopy = Box<dyn FnMut(&mut MemoryKeychain, &str, usize)>;

/// A memory keychain in which another copy of the store may change the floor item before each
/// floor read.
pub(crate) struct FloorRace {
    pub(crate) inner: RefCell<MemoryKeychain>,
    other: RefCell<OtherCopy>,
    pub(crate) reads: Cell<usize>,
}

impl FloorRace {
    pub(crate) fn new(
        inner: MemoryKeychain,
        other: impl FnMut(&mut MemoryKeychain, &str, usize) + 'static,
    ) -> Self {
        Self {
            inner: RefCell::new(inner),
            other: RefCell::new(Box::new(other)),
            reads: Cell::new(0),
        }
    }

    /// Returns the bytes of the floor item `account`.
    pub(crate) fn floor(&self, account: &str) -> Option<Vec<u8>> {
        let item = self.inner.borrow().get(FLOOR, account).unwrap();
        item.map(|item| item.as_bytes().to_vec())
    }
}

impl KeychainBackend for FloorRace {
    fn get(&self, domain: KeychainDomain, account: &str) -> Result<Option<Secret>, KeychainError> {
        if domain == FLOOR {
            self.reads.set(self.reads.get() + 1);
            let inner = &mut self.inner.borrow_mut();
            (self.other.borrow_mut())(inner, account, self.reads.get());
        }
        self.inner.borrow().get(domain, account)
    }
    fn set(&mut self, domain: KeychainDomain, acct: &str, val: &[u8]) -> Result<(), KeychainError> {
        self.inner.get_mut().set(domain, acct, val)
    }
    fn delete(&mut self, domain: KeychainDomain, account: &str) -> Result<(), KeychainError> {
        self.inner.get_mut().delete(domain, account)
    }
    fn contains(&self, domain: KeychainDomain, account: &str) -> Result<bool, KeychainError> {
        self.inner.borrow().contains(domain, account)
    }
    fn list_accounts(&self, domain: KeychainDomain) -> Result<Vec<String>, KeychainError> {
        self.inner.borrow().list_accounts(domain)
    }
}

/// `Store::open` reads the floor three times, and the raise reads the floor once more when the
/// floor holds the generation. The fifth read is the open's last floor check.
const LAST_CHECK: usize = 5;

/// What another copy leaves in the floor item right before the open's last check.
#[derive(Clone, Copy, Debug)]
enum Change {
    Lower,
    Malform,
    Delete,
}

impl Change {
    fn apply(self, kc: &mut MemoryKeychain, account: &str) {
        let done = match self {
            Self::Lower => kc.set(FLOOR, account, &0u64.to_le_bytes()),
            Self::Malform => kc.set(FLOOR, account, b"short"),
            Self::Delete => kc.delete(FLOOR, account),
        };
        done.unwrap();
    }
}

/// Makes a keychain wallet and returns a keychain whose open's last floor check finds `change`,
/// with the floor account and the wallet's generation.
fn wallet_whose_floor_changes(dir: &TestDir, change: Change) -> (FloorRace, String, u64) {
    let mut inner = MemoryKeychain::new();
    let wallet = create_wallet(&dir.wallet(), CreateAuth::Keychain, &mut inner, T0).unwrap();
    let account = floor_account(wallet.store_id());
    let generation = wallet.generation().unwrap();
    drop(wallet);
    let kc = FloorRace::new(inner, move |kc, account, read| {
        if read == LAST_CHECK {
            change.apply(kc, account);
        }
    });
    (kc, account, generation)
}

#[test]
fn an_open_raises_a_floor_that_fell_during_the_open() {
    let dir = TestDir::new("floor-falls-open");
    let (mut kc, account, generation) = wallet_whose_floor_changes(&dir, Change::Lower);
    let opened = open_with_keychain(&dir.wallet(), &mut kc, MissingFloor::Refuse);
    drop(opened.expect("open"));
    assert!(
        kc.reads.get() >= LAST_CHECK,
        "{} floor reads",
        kc.reads.get()
    );
    assert_eq!(kc.floor(&account), Some(generation.to_le_bytes().to_vec()));
}

#[test]
fn an_open_refuses_a_floor_that_vanished_until_the_user_confirms() {
    for change in [Change::Delete, Change::Malform] {
        let dir = TestDir::new("floor-vanishes-open");
        let (mut kc, _, _) = wallet_whose_floor_changes(&dir, change);
        let refused = open_with_keychain(&dir.wallet(), &mut kc, MissingFloor::Refuse);
        assert_eq!(
            refused.err(),
            Some(StorageError::MissingFloor),
            "{change:?}"
        );
        let dir = TestDir::new("floor-vanishes-confirmed");
        let (mut kc, account, generation) = wallet_whose_floor_changes(&dir, change);
        let opened = open_with_keychain(&dir.wallet(), &mut kc, MissingFloor::Accept);
        drop(opened.unwrap_or_else(|e| panic!("{change:?}: {e:?}")));
        let raised = Some(generation.to_le_bytes().to_vec());
        assert_eq!(kc.floor(&account), raised, "{change:?}");
    }
}
