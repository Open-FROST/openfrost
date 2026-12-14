//! The crash harness's recovery: the app's path from any state that a run leaves to a directory
//! without a wallet, through public calls only.

#![forbid(unsafe_code)]

use ofw_keyslot::{MissingFloor, Password};

use crate::keychain::KeychainDomain;
use crate::tests_crash_support::Case;
use crate::tests_lifecycle::T0;
use crate::unlock::{CreateAuth, WalletProbe};
use crate::wallet_create::create_wallet;
use crate::wallet_dir::{
    open_with_keychain, open_with_password, probe_wallet, repair_wallet_permissions,
};
use crate::wallet_erase::erase_wallet;
use crate::StorageError;

/// Brings the directory to a state without a wallet. Probe picks the step, as in the app. An
/// empty directory gets a new wallet, which an erase then removes again. A committed wallet opens
/// with each credential that the scenario gave the wallet before the erase.
pub(crate) fn recover(case: &mut Case, password: Option<&Password>, trace: &str) {
    if !case.exists() {
        let probed = probe_wallet(&case.dir, &case.kc);
        assert_eq!(
            probed,
            Ok(WalletProbe::Empty),
            "{trace}: probe of an absent folder"
        );
        return recreate(case, trace);
    }
    match probe_wallet(&case.dir, &case.kc) {
        Ok(WalletProbe::Empty) => recreate(case, trace),
        Ok(WalletProbe::ErasePending) => erase(case, "resumed erase", trace),
        Ok(WalletProbe::Locked { slot_count, .. }) => {
            if !case.below_floor {
                open_committed(case, password, slot_count, trace);
            }
            erase(case, "erase", trace);
        }
        Err(StorageError::PermissionsChanged) => repair_then_create(case, trace),
        Err(err) => panic!("{trace}: probe: {err:?}"),
    }
}

/// Handles a folder with another mode. Restore gives a found folder its prior mode, and a crash
/// can stop create before its mode fix. Neither folder holds a wallet, so the repair refuses.
fn repair_then_create(case: &mut Case, trace: &str) {
    let repaired = repair_wallet_permissions(&case.dir);
    assert_eq!(repaired, Err(StorageError::NotFound), "{trace}: repair");
    recreate(case, trace);
}

fn recreate(case: &mut Case, trace: &str) {
    let created = create_wallet(&case.dir, CreateAuth::Keychain, &mut case.kc, T0);
    drop(created.unwrap_or_else(|e| panic!("{trace}: the next create: {e:?}")));
    erase(case, "erase after the next create", trace);
}

fn erase(case: &mut Case, what: &str, trace: &str) {
    let erased = erase_wallet(&case.dir, &mut case.kc);
    erased.unwrap_or_else(|e| panic!("{trace}: {what}: {e:?}"));
}

type Opened = (Result<(), StorageError>, Option<Result<(), StorageError>>);

/// Opens a wallet with its keychain item and with `password`, under one floor rule.
fn open_both(case: &mut Case, password: Option<&Password>, missing: MissingFloor) -> Opened {
    let dir = case.dir.clone();
    let by_keychain = open_with_keychain(&dir, &mut case.kc, missing).map(drop);
    let by_password =
        password.map(|p| open_with_password(&dir, p, &mut case.kc, missing).map(drop));
    (by_keychain, by_password)
}

/// Opens a committed wallet with each credential that the scenario requires. The keychain item
/// must open a wallet whose scenario enrolled a keychain slot. The password must open a wallet that holds the
/// password's slot. It refuses a missing floor first, and confirms the floor only when the floor
/// item is really gone.
fn open_committed(case: &mut Case, password: Option<&Password>, slots: usize, trace: &str) {
    let keychain = case.opens_with_keychain;
    let password = password.filter(|_| slots > 1 || !keychain);
    if !keychain && password.is_none() {
        return;
    }
    let mut opened = open_both(case, password, MissingFloor::Refuse);
    let missing = Err(StorageError::MissingFloor);
    if opened.0 == missing || opened.1.as_ref() == Some(&missing) {
        let floors = case.own_accounts(KeychainDomain::VersionFloor);
        assert!(
            floors.is_empty(),
            "{trace}: refused the floor items {floors:?}"
        );
        opened = open_both(case, password, MissingFloor::Accept);
    }
    let (by_keychain, by_password) = opened;
    let keychain_ok = !keychain || by_keychain.is_ok();
    let password_ok = by_password.is_none_or(|opened| opened.is_ok());
    assert!(
        keychain_ok && password_ok,
        "{trace}: committed wallet: keychain {by_keychain:?}, password {by_password:?}"
    );
}
