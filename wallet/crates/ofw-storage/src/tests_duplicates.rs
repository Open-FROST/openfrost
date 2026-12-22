//! Two searchable keychains can return one account name for two live items.

#![forbid(unsafe_code)]

use ofw_secret::Secret;

use crate::tests_lifecycle::{TestDir, T0};
use crate::{
    create_wallet, erase_wallet, probe_wallet, pwslot_account, CreateAuth, KeychainBackend,
    KeychainDomain, KeychainError, MemoryKeychain, StorageError, WalletProbe,
};

struct SearchList {
    first: MemoryKeychain,
    second: MemoryKeychain,
}

impl KeychainBackend for SearchList {
    fn get(&self, d: KeychainDomain, a: &str) -> Result<Option<Secret>, KeychainError> {
        match self.first.get(d, a)? {
            None => self.second.get(d, a),
            some => Ok(some),
        }
    }

    fn set(&mut self, d: KeychainDomain, a: &str, value: &[u8]) -> Result<(), KeychainError> {
        self.first.set(d, a, value)
    }

    fn delete(&mut self, d: KeychainDomain, a: &str) -> Result<(), KeychainError> {
        if self.first.contains(d, a)? {
            self.first.delete(d, a)
        } else {
            self.second.delete(d, a)
        }
    }

    fn contains(&self, d: KeychainDomain, a: &str) -> Result<bool, KeychainError> {
        Ok(self.first.contains(d, a)? || self.second.contains(d, a)?)
    }

    fn list_accounts(&self, d: KeychainDomain) -> Result<Vec<String>, KeychainError> {
        let mut accounts = self.first.list_accounts(d)?;
        accounts.extend(self.second.list_accounts(d)?);
        accounts.sort();
        accounts.dedup();
        Ok(accounts)
    }
}

#[test]
fn erase_keeps_its_record_if_a_second_live_match_survives() {
    let dir = TestDir::new("two-keychains");
    let path = dir.wallet();
    let mut kc = SearchList {
        first: MemoryKeychain::new(),
        second: MemoryKeychain::new(),
    };
    let wallet = create_wallet(&path, CreateAuth::Keychain, &mut kc, T0).unwrap();
    let account = pwslot_account(wallet.store_id(), wallet.slot_ids().unwrap()[0]);
    drop(wallet);
    let domain = KeychainDomain::UnlockSecret;
    let secret = kc.first.get(domain, &account).unwrap().unwrap();
    kc.second.set(domain, &account, secret.as_bytes()).unwrap();
    drop(secret);

    let result = erase_wallet(&path, &mut kc);
    assert_eq!(
        result,
        Err(StorageError::Keychain(KeychainError::DuplicateItem))
    );
    assert_eq!(probe_wallet(&path, &kc), Ok(WalletProbe::ErasePending));
    assert!(kc.second.contains(domain, &account).unwrap());
    erase_wallet(&path, &mut kc).unwrap();
    assert!(!kc.contains(domain, &account).unwrap());
}
