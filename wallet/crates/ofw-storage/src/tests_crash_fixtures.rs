//! Each erase scenario starts from a fresh keychain wallet and changes the wallet's items.

#![forbid(unsafe_code)]

use ofw_keyslot::StoreId;

use crate::keychain::{floor_account, pwslot_account, KeychainBackend, KeychainDomain};
use crate::layout::{
    ERASE_FILE, ERASE_RECORD, ERASE_TEMP_FILE, KEYRING_TEMP_FILE, STATE_TEMP_FILE,
};
use crate::tests_crash_support::{orphan_of, Case};
use crate::tests_create::{private_dir, private_file};
use crate::tests_lifecycle::T0;
use crate::unlock::CreateAuth;
use crate::wallet_create::create_wallet;

/// Sizes a snapshot so that its sealed state file spans several wipe chunks.
const LARGE_SNAPSHOT: usize = 20 * 1024;

const UNLOCK: KeychainDomain = KeychainDomain::UnlockSecret;

/// Names the first state folder of a new wallet.
const ACTIVE_STATE: &str = "state-0000000000000001";
/// Names a state folder that no generation of the fixture's store uses.
const OBSOLETE_STATE: &str = "state-00000000000000ab";

/// Names the floor item that every erase keeps, with the value that the item holds once an open
/// raised the floor. A create case has none. A rolled-back create keeps its floor item too, and
/// `expect_committed_floor` names the item from the keyring that the run left.
#[derive(Clone, Debug)]
pub(crate) struct ExpectedFloor {
    pub(crate) account: String,
    pub(crate) value: Vec<u8>,
    /// Marks a start without the item. Only an open raises the floor again.
    pub(crate) missing_until_open: bool,
}

/// Names the state that an erase run starts from. Every wallet starts with an orphaned item of
/// its store.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Erase {
    /// The run erases the wallet as made.
    Fresh,
    /// The wallet lost its floor item, so the open inside erase raises the floor again.
    NoFloor,
    /// The wallet lost its keychain item, so nothing proves ownership. The orphaned item stays.
    NotOwned,
    /// Create stopped before the promotion, and then the folder moved. The staging item of the old
    /// path and the orphaned item must both stay.
    Moved,
    /// The floor passed the keyring's generation. The live item opens only an older copy, which
    /// proves nothing, so the items stay.
    BelowFloor,
    /// The run resumes an erase that crashed at the numbered call.
    ResumedAt(usize),
    /// A create crashed before `keyring`'s rename, leaving populated temp files under the record.
    InterruptedCreateTemps,
    /// A resumed erase finds populated `state.tmp`, `keyring.tmp` and `erase.tmp` next to `keyring`.
    ResumedWithTemps,
}

/// Makes a keychain wallet with a large state and an orphaned item. Returns the store and the
/// live item's account.
fn wallet_case() -> (Case, StoreId, String) {
    let mut case = Case::new("crash-erase", false);
    let created = create_wallet(&case.dir, CreateAuth::Keychain, &mut case.kc, T0);
    let mut wallet = created.unwrap();
    wallet
        .save_snapshot(&[0x5a; LARGE_SNAPSHOT], T0 + 1)
        .unwrap();
    let (store, slot) = (wallet.store_id(), wallet.slot_ids().unwrap()[0]);
    drop(wallet);
    case.mark_found();
    plant_obsolete_state(&case);
    let live = pwslot_account(store, slot);
    case.kc
        .inner
        .set(UNLOCK, &orphan_of(&live), &[0x66; 32])
        .unwrap();
    let account = floor_account(store);
    let floor = case.kc.inner.get(KeychainDomain::VersionFloor, &account);
    case.floor = Some(ExpectedFloor {
        account,
        value: floor.unwrap().unwrap().as_bytes().to_vec(),
        missing_until_open: false,
    });
    (case, store, live)
}

/// Makes the wallet's state for `start`.
pub(crate) fn start_wallet(start: Erase) -> Case {
    if matches!(start, Erase::InterruptedCreateTemps) {
        return interrupted_create_temps();
    }
    if matches!(start, Erase::Moved) {
        return moved_create();
    }
    let (mut case, store, live) = wallet_case();
    let (floor, orphan) = (floor_account(store), orphan_of(&live));
    case.opens_with_keychain = matches!(
        start,
        Erase::Fresh | Erase::NoFloor | Erase::ResumedAt(_) | Erase::ResumedWithTemps
    );
    match start {
        Erase::NoFloor => no_floor(&mut case, &floor),
        Erase::NotOwned => {
            case.kc.inner.delete(UNLOCK, &live).unwrap();
            case.keep(UNLOCK, &orphan);
        }
        Erase::BelowFloor => raise_floor_past(&mut case, &floor, [&live, &orphan]),
        Erase::ResumedWithTemps => plant_record_and_temps(&case),
        Erase::Fresh | Erase::ResumedAt(_) | Erase::InterruptedCreateTemps | Erase::Moved => {}
    }
    case
}

/// Deletes the floor item, which the open inside erase or recovery raises again.
fn no_floor(case: &mut Case, floor: &str) {
    case.kc
        .inner
        .delete(KeychainDomain::VersionFloor, floor)
        .unwrap();
    case.floor.as_mut().unwrap().missing_until_open = true;
}

fn promotion_index() -> usize {
    use crate::tests_crash_scenario::{create, Create};
    use crate::tests_crash_support::planned;

    static POSITION: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *POSITION.get_or_init(|| {
        let mut twin = Case::new("promotion", false);
        let (result, calls) = planned(None, &mut twin, |c| create(c, Create::Keychain));
        result.unwrap();
        calls.iter().position(|c| c.op == "kc.set.pwslot").unwrap()
    })
}

/// Stop before promotion, while the real record, keyring, floor and staging item coexist.
fn moved_create() -> Case {
    use crate::fault::plan::Mode;
    use crate::tests_crash_scenario::{create, Create};
    use crate::tests_crash_support::planned;

    let mut case = Case::new("move-create", false);
    let at = promotion_index();
    let (result, calls) = planned(Some((at, Mode::Crash)), &mut case, |c| {
        create(c, Create::Keychain)
    });
    assert_eq!(calls[at].op, "kc.set.pwslot");
    assert_eq!(result, Err(crate::StorageError::ErasePending));
    case.mark_found();
    case.keep(UNLOCK, &case.staging());
    keep_orphan(&mut case);
    let moved = case.dir.with_file_name("moved");
    std::fs::rename(&case.dir, &moved).unwrap();
    case.dir = moved;
    let probe = crate::probe_wallet(&case.dir, &case.kc);
    assert_eq!(probe, Ok(crate::WalletProbe::ErasePending));
    case
}

fn keep_orphan(case: &mut Case) {
    use ofw_keyslot::{Keyring, Platform};

    let data = std::fs::read(case.dir.join(crate::layout::KEYRING_FILE)).unwrap();
    let keyring = Keyring::parse(&data, Platform::Desktop).unwrap();
    let slot = crate::unlock::password_slot_ids(&keyring)[0];
    let live = pwslot_account(keyring.header().store_id, slot);
    assert!(!case.kc.inner.contains(UNLOCK, &live).unwrap());
    let orphan = orphan_of(&live);
    case.kc.inner.set(UNLOCK, &orphan, &[0x66; 32]).unwrap();
    case.keep(UNLOCK, &orphan);
    crate::tests_crash_recover::expect_committed_floor(case, "moved");
    assert!(case.floor.is_some());
}

/// Raises the floor past the keyring's generation.
fn raise_floor_past(case: &mut Case, floor: &str, items: [&str; 2]) {
    let kc = &mut case.kc.inner;
    let read = kc
        .get(KeychainDomain::VersionFloor, floor)
        .unwrap()
        .unwrap();
    let generation = u64::from_le_bytes(read.as_bytes().try_into().unwrap());
    let raised = (generation + 1).to_le_bytes();
    kc.set(KeychainDomain::VersionFloor, floor, &raised)
        .unwrap();
    case.floor.as_mut().unwrap().value = raised.to_vec();
    for item in items {
        case.keep(UNLOCK, item);
    }
    case.keep(KeychainDomain::VersionFloor, floor);
    case.below_floor = true;
}

/// Plants the state folder of an older generation, which the cleanup inside erase's open wipes.
fn plant_obsolete_state(case: &Case) {
    let obsolete = private_dir(&case.dir.join(OBSOLETE_STATE));
    private_file(&obsolete.join("state"), &[0x5b; 3 * 1024]);
}

/// Plants the erase record and populated `state.tmp`, `keyring.tmp` and `erase.tmp` files.
fn plant_record_and_temps(case: &Case) {
    private_file(&case.dir.join(ERASE_FILE), ERASE_RECORD);
    private_file(
        &case.dir.join(ACTIVE_STATE).join(STATE_TEMP_FILE),
        &[0x5c; 3 * 1024],
    );
    private_file(&case.dir.join(KEYRING_TEMP_FILE), &[0x5d; 2 * 1024]);
    private_file(&case.dir.join(ERASE_TEMP_FILE), b"OFER");
}

/// Models an interrupted create before `keyring`'s rename: record, staging secret, state file and
/// all three populated temporary files exist, with no `keyring` yet.
fn interrupted_create_temps() -> Case {
    let mut case = Case::new("crash-erase-temps", false);
    private_dir(&case.dir);
    case.mark_found();
    let state_dir = private_dir(&case.dir.join(ACTIVE_STATE));
    private_file(&state_dir.join("state"), &[0x5a; 3 * 1024]);
    plant_record_and_temps(&case);
    let staging = case.staging();
    case.kc.inner.set(UNLOCK, &staging, &[0x71; 32]).unwrap();
    case
}
