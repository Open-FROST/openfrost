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
    let mut kc = search_list();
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

fn search_list() -> SearchList {
    SearchList {
        first: MemoryKeychain::new(),
        second: MemoryKeychain::new(),
    }
}

fn check_staging_warning(auth: CreateAuth<'_>) {
    let dir = TestDir::new("duplicate-staging");
    let path = crate::tests_create::private_dir(&dir.wallet());
    let mut kc = search_list();
    let account = crate::unlock::staging_account_for_dir(&path).unwrap();
    let domain = KeychainDomain::UnlockSecret;
    kc.first.set(domain, &account, b"old").unwrap();
    kc.second.set(domain, &account, b"other").unwrap();
    let wallet = create_wallet(&path, auth, &mut kc, T0).unwrap();
    assert!(kc.second.contains(domain, &account).unwrap());
    assert_eq!(
        wallet.keychain_cleanup_issue(),
        Some(KeychainError::DuplicateItem)
    );
}

#[test]
fn promotion_reports_a_second_staging_item() {
    check_staging_warning(CreateAuth::Keychain);
}

#[test]
fn password_create_reports_a_second_staging_item() {
    let pass = crate::tests_lifecycle::pw("duplicate-staging-pass");
    check_staging_warning(CreateAuth::Password {
        typed: &pass,
        retyped: &pass,
    });
}

#[test]
fn replacement_reports_a_surviving_orphan_and_open_retries() {
    let dir = TestDir::new("duplicate-orphan");
    let (path, mut kc) = (dir.wallet(), search_list());
    let mut wallet = create_wallet(&path, CreateAuth::Keychain, &mut kc, T0).unwrap();
    let slot = wallet.slot_ids().unwrap()[0];
    let account = pwslot_account(wallet.store_id(), slot);
    let domain = KeychainDomain::UnlockSecret;
    let secret = kc.first.get(domain, &account).unwrap().unwrap();
    kc.second.set(domain, &account, secret.as_bytes()).unwrap();
    drop(secret);
    let pass = crate::tests_lifecycle::pw("new-password-after-keychain");
    wallet
        .replace_password_slot(crate::Reauth::Keychain, slot, &pass, &pass, &mut kc, T0 + 1)
        .unwrap();
    assert!(kc.second.contains(domain, &account).unwrap());
    assert_eq!(
        wallet.keychain_cleanup_issue(),
        Some(KeychainError::DuplicateItem)
    );
    drop(wallet);
    let missing = ofw_keyslot::MissingFloor::Refuse;
    let wallet = crate::open_with_password(&path, &pass, &mut kc, missing).unwrap();
    assert_eq!(wallet.keychain_cleanup_issue(), None);
    assert!(!kc.contains(domain, &account).unwrap());
}
