//! The crash harness's recovery: the app's path from any state that a run leaves to a directory
//! without a wallet, through public calls only.

#![forbid(unsafe_code)]

use std::fs;

use ofw_keyslot::{Keyring, MissingFloor, Password, Platform};

use crate::keychain::{floor_account, KeychainBackend, KeychainDomain};
use crate::layout::KEYRING_FILE;
use crate::tests_crash_fixtures::ExpectedFloor;
use crate::tests_crash_support::{planned, Case};
use crate::tests_lifecycle::T0;
use crate::unlock::{CreateAuth, WalletProbe};
use crate::wallet_create::create_wallet;
use crate::wallet_dir::{
    open_with_keychain, open_with_password, probe_wallet, repair_wallet_permissions,
};
use crate::wallet_erase::erase_wallet;
use crate::StorageError;

const FLOOR: KeychainDomain = KeychainDomain::VersionFloor;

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
        Ok(WalletProbe::NeedsRecovery) => panic!("{trace}: unrecorded wallet fragments"),
        Ok(WalletProbe::Empty) => recreate(case, trace),
        Ok(WalletProbe::ErasePending) => erase(case, "resumed erase", trace),
        Ok(WalletProbe::Locked { .. }) => {
            if !case.below_floor {
                open_committed(case, password, trace);
            }
            erase(case, "erase", trace);
        }
        Err(StorageError::PermissionsChanged) => repair_then_create(case, trace),
        Err(err) => panic!("{trace}: probe: {err:?}"),
    }
}

/// Handles a folder with another mode. A failure or a crash can stop create before its mode fix
/// of a found folder. The folder keeps every owner bit, so the repair clears the other bits.
fn repair_then_create(case: &mut Case, trace: &str) {
    let repaired = repair_wallet_permissions(&case.dir);
    assert_eq!(repaired, Ok(()), "{trace}: repair");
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

/// Names where a keychain open found its secret.
#[derive(Debug, PartialEq)]
enum Via {
    Live,
    Staging,
}

type Opened = (Result<Via, StorageError>, Option<Result<(), StorageError>>);

/// Names the floor item of the keyring that a create run left. Recovery opens the wallet, so the
/// item ends at the keyring's generation, and the erase after the open keeps the item. A run that
/// kept its record may stop before the floor's raise, and the resumed erase then never raises the
/// floor. Only the record guards a wiped keyring.
pub(crate) fn expect_committed_floor(case: &mut Case, trace: &str) {
    let Ok(bytes) = fs::read(case.dir.join(KEYRING_FILE)) else {
        return;
    };
    let Ok(keyring) = Keyring::parse(&bytes, Platform::Desktop) else {
        return assert!(case.has_record(), "{trace}: a bad keyring without a record");
    };
    let (store, generation) = (keyring.header().store_id, keyring.header().generation);
    let account = floor_account(store);
    let present = case.kc.inner.get(FLOOR, &account).unwrap().is_some();
    if case.has_record() && !present {
        return;
    }
    case.floor = Some(ExpectedFloor {
        account,
        value: generation.to_le_bytes().to_vec(),
        missing_until_open: !present,
    });
}

/// Opens a wallet with its keychain item and with `password`, under one floor rule. A keychain
/// open that read the staging item reports `Via::Staging`.
fn open_both(case: &mut Case, password: Option<&Password>, missing: MissingFloor) -> Opened {
    let dir = case.dir.clone();
    let open = |case: &mut Case| open_with_keychain(&dir, &mut case.kc, missing);
    let (by_keychain, calls) = planned(None, case, open);
    let staged = calls.iter().any(|call| call.op == "kc.get.staging");
    let by_keychain = by_keychain.map(|_| if staged { Via::Staging } else { Via::Live });
    let by_password =
        password.map(|p| open_with_password(&dir, p, &mut case.kc, missing).map(drop));
    (by_keychain, by_password)
}

/// Reports whether the store's floor item is gone. Without a named item, any floor item of the
/// wallet counts.
fn floor_gone(case: &Case) -> bool {
    match &case.floor {
        Some(floor) => case.kc.inner.get(FLOOR, &floor.account).unwrap().is_none(),
        None => case.own_accounts(FLOOR).is_empty(),
    }
}

/// Checks that each required open refused a missing floor, and that no open refused a present
/// floor.
fn assert_refusal(opened: &Opened, keychain: bool, gone: bool, trace: &str) {
    let missing = |err: Option<&StorageError>| err == Some(&StorageError::MissingFloor);
    let by_keychain = missing(opened.0.as_ref().err());
    let by_password = opened
        .1
        .as_ref()
        .map(|result| missing(result.as_ref().err()));
    let refused = (!keychain || by_keychain) && by_password != Some(false);
    let any = by_keychain || by_password == Some(true);
    assert!(
        if gone { refused } else { !any },
        "{trace}: floor gone {gone}, opens {opened:?}"
    );
}

/// Opens a committed wallet with each credential that the scenario gave the wallet. The live
/// keychain item must open a wallet whose scenario enrolled a keychain slot, because create
/// promoted the secret before it removed its record. Staging recovery would hide a broken live
/// item. `password` must open the wallet too. The scenario decides, not the slot count, because
/// only a whole wallet commits without its record. Each open refuses a missing floor first, and
/// confirms the floor only when the floor item is really gone.
fn open_committed(case: &mut Case, password: Option<&Password>, trace: &str) {
    let keychain = case.opens_with_keychain;
    if !keychain && password.is_none() {
        return;
    }
    let gone = floor_gone(case);
    let mut opened = open_both(case, password, MissingFloor::Refuse);
    assert_refusal(&opened, keychain, gone, trace);
    if gone {
        opened = open_both(case, password, MissingFloor::Accept);
    }
    let (by_keychain, by_password) = opened;
    let keychain_ok = !keychain || by_keychain == Ok(Via::Live);
    let password_ok = by_password.is_none_or(|opened| opened.is_ok());
    assert!(
        keychain_ok && password_ok,
        "{trace}: committed wallet: keychain {by_keychain:?}, password {by_password:?}"
    );
}

/// Recovery opens a committed wallet with every credential of its scenario, whatever the slot
/// count. A keychain wallet whose scenario claims a password it lacks thus fails recovery.
#[test]
#[should_panic(expected = "committed wallet")]
fn recovery_opens_with_every_credential_of_the_scenario() {
    let mut case = Case::new("recover-credentials", false);
    let created = create_wallet(&case.dir, CreateAuth::Keychain, &mut case.kc, T0);
    drop(created.unwrap());
    case.opens_with_keychain = true;
    expect_committed_floor(&mut case, "one keychain slot");
    let password = crate::tests_lifecycle::pw("correct-horse-not-enrolled");
    recover(&mut case, Some(&password), "one keychain slot");
}

/// Recovery opens a committed keychain wallet only through its live item. A broken live item
/// next to a good staging item thus fails recovery.
#[test]
#[should_panic(expected = "committed wallet")]
fn recovery_opens_a_committed_wallet_through_its_live_item() {
    let mut case = Case::new("recover-live-item", false);
    let created = create_wallet(&case.dir, CreateAuth::Keychain, &mut case.kc, T0);
    drop(created.unwrap());
    let unlock = KeychainDomain::UnlockSecret;
    let accounts = case.own_accounts(unlock);
    let live = accounts.iter().find(|acct| acct.starts_with("pwslot."));
    let live = live.unwrap();
    let secret = case.kc.inner.get(unlock, live).unwrap().unwrap();
    let broken = vec![0x55; secret.len()];
    case.kc
        .inner
        .set(unlock, &case.staging(), secret.as_bytes())
        .unwrap();
    case.kc.inner.set(unlock, live, &broken).unwrap();
    case.opens_with_keychain = true;
    expect_committed_floor(&mut case, "a broken live item");
    recover(&mut case, None, "a broken live item");
}
