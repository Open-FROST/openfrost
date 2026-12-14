//! Tests for explicit re-keys, slot replacement, PinStore, poisoning, erasure and lock wipes.

#![forbid(unsafe_code)]

use ofw_keyslot::{ChangeError, MissingFloor, SlotId};
use ofw_secret::Secret;
use ofw_tls::{CertPin, PinStore, PinTarget, ServerName};

use crate::fault::plan::{self, Mode};
use crate::keychain::{
    floor_account, pwslot_account, KeychainBackend, KeychainDomain, MemoryKeychain,
};
use crate::record::RecordKey;
use crate::tests_lifecycle::{pw, TestDir, T0};
use crate::unlock::{CreateAuth, Reauth};
use crate::wallet_create::create_wallet;
use crate::wallet_dir::{open_with_keychain, open_with_password};
use crate::wallet_erase::erase_wallet;
use crate::wallet_session::OpenedWallet;
use crate::StorageError;

fn target(host: &str, port: u16) -> PinTarget {
    PinTarget::new(ServerName::parse(host).unwrap(), port)
}

const OLD_PASSWORD: &str = "old-password-slot-1";
const NEW_PASSWORD: &str = "new-password-slot-2";

/// Replaces a password wallet's only slot, which re-keys the store.
fn replace_only_slot(
    w: &mut OpenedWallet,
    kc: &mut MemoryKeychain,
) -> Result<SlotId, StorageError> {
    let (old, new) = (pw(OLD_PASSWORD), pw(NEW_PASSWORD));
    let slot = w.slot_ids().unwrap()[0];
    w.replace_password_slot(Reauth::Password(&old), slot, &new, &new, kc, T0 + 60)
}

fn password_wallet(dir: &TestDir, kc: &mut MemoryKeychain) -> OpenedWallet {
    let old = pw(OLD_PASSWORD);
    let auth = CreateAuth::Password {
        typed: &old,
        retyped: &old,
    };
    create_wallet(&dir.wallet(), auth, kc, T0).unwrap()
}

#[test]
fn a_slot_replacement_rotates_the_state_dir_and_preserves_records() {
    let dir = TestDir::new("rekey");
    let mut kc = MemoryKeychain::new();
    let mut w = password_wallet(&dir, &mut kc);
    w.save_snapshot(b"keep-me", T0 + 5).unwrap();
    assert_eq!(w.state_gen(), Some(1));
    replace_only_slot(&mut w, &mut kc).unwrap();
    assert_eq!(w.state_gen(), Some(2));
    assert_eq!(w.snapshot(), Some(&b"keep-me"[..]));
    assert!(!dir.wallet().join("state-0000000000000001").exists());
}

/// Returns the numbered call of a slot replacement that reads the new state for adoption. That
/// read follows the keyring's rename.
fn adoption_read() -> usize {
    let dir = TestDir::new("rekey-trace");
    let mut kc = MemoryKeychain::new();
    let mut w = password_wallet(&dir, &mut kc);
    plan::arm(None);
    replace_only_slot(&mut w, &mut kc).unwrap();
    let calls = plan::disarm();
    let renamed = calls.iter().rposition(|op| *op == "rename").unwrap();
    renamed
        + calls[renamed..]
            .iter()
            .position(|op| *op == "read")
            .unwrap()
}

#[test]
fn a_rekey_that_cannot_adopt_its_state_leaves_the_session_metadata_unknown() {
    let at = adoption_read();
    let dir = TestDir::new("rekey-adopt-fails");
    let mut kc = MemoryKeychain::new();
    let mut w = password_wallet(&dir, &mut kc);
    plan::arm(Some((at, Mode::FailOnce)));
    let err = replace_only_slot(&mut w, &mut kc).unwrap_err();
    plan::disarm();
    assert!(matches!(
        err,
        StorageError::KeyslotChange(ChangeError::Damaged(_))
    ));
    assert!(w.is_locked());
    assert_eq!(
        (w.generation(), w.state_gen(), w.slot_ids()),
        (None, None, None)
    );
    drop(w);
    let new = pw(NEW_PASSWORD);
    let refuse = MissingFloor::Refuse;
    let reopened = open_with_password(&dir.wallet(), &new, &mut kc, refuse).unwrap();
    assert_eq!(reopened.generation(), Some(2));
}

#[test]
fn add_and_replace_password_slot_sweeps_old_keychain_item() {
    let dir = TestDir::new("replace");
    let (wdir, mut kc) = (dir.wallet(), MemoryKeychain::new());
    let mut w = create_wallet(&wdir, CreateAuth::Keychain, &mut kc, T0).unwrap();
    let (store_id, old_kc_slot) = (w.store_id(), w.slot_ids().unwrap()[0]);
    let (p1, p2) = (pw("added-password-slot-1"), pw("replaced-password-slot-2"));
    let added = w
        .add_password_slot(Reauth::Keychain, &p1, &p1, &mut kc)
        .unwrap();
    let new_slot = w
        .replace_password_slot(
            Reauth::Password(&p1),
            old_kc_slot,
            &p2,
            &p2,
            &mut kc,
            T0 + 100,
        )
        .unwrap();
    assert_ne!(new_slot, old_kc_slot);
    assert!(w.slot_ids().unwrap().contains(&added));
    let old_acct = pwslot_account(store_id, old_kc_slot);
    assert!(kc
        .get(KeychainDomain::UnlockSecret, &old_acct)
        .unwrap()
        .is_none());
    drop(w);
    assert!(open_with_password(&wdir, &p2, &mut kc, MissingFloor::Refuse).is_ok());
}

#[test]
fn pin_store_persists_refuses_overwrite_and_rolls_back_pre_rename() {
    let dir = TestDir::new("pins");
    let (wdir, mut kc) = (dir.wallet(), MemoryKeychain::new());
    let mut w = create_wallet(&wdir, CreateAuth::Keychain, &mut kc, T0).unwrap();
    let (tgt, pin) = (
        target("electrum.example", 50002),
        CertPin::SpkiSha256([0xAB; 32]),
    );
    {
        let mut s = w.pin_store(T0 + 1);
        assert_eq!(s.get_pin(&tgt).unwrap(), None);
        s.record_first_use(&tgt, pin).unwrap();
        assert_eq!(s.get_pin(&tgt).unwrap(), Some(pin));
        assert!(s
            .record_first_use(&tgt, CertPin::LeafSha256([0xCD; 32]))
            .is_err());
    }
    let second = target("backup.example", 50002);
    w.states.set_fail_next_pre_sync(true);
    assert!(w
        .pin_store(T0 + 2)
        .record_first_use(&second, CertPin::LeafSha256([0xEF; 32]))
        .is_err());
    assert!(!w.is_poisoned() && !w.pins().contains_key(&second));
    drop(w);
    let ok = open_with_keychain(&wdir, &mut kc, MissingFloor::Refuse).unwrap();
    assert_eq!(ok.pins().get(&tgt), Some(&pin));
}

#[test]
fn post_rename_sync_failure_aligns_memory_and_poisons_writes() {
    let dir = TestDir::new("poison");
    let (wdir, mut kc) = (dir.wallet(), MemoryKeychain::new());
    let mut w = create_wallet(&wdir, CreateAuth::Keychain, &mut kc, T0).unwrap();
    w.states.set_fail_next_post_sync(true);
    let err1 = w.save_snapshot(b"after", T0 + 2).unwrap_err();
    let err2 = w.save_snapshot(b"blocked", T0 + 3).unwrap_err();
    assert_eq!(
        (err1, err2),
        (StorageError::Poisoned, StorageError::Poisoned)
    );
    assert!(w.is_poisoned() && w.snapshot() == Some(&b"after"[..]));
    drop(w);
    let ok = open_with_keychain(&wdir, &mut kc, MissingFloor::Refuse).unwrap();
    assert_eq!(ok.snapshot(), Some(&b"after"[..]));
}

#[test]
fn erase_wallet_wipes_files_and_unlock_secrets_while_preserving_floor() {
    let dir = TestDir::new("erase");
    let (wdir, mut kc) = (dir.wallet(), MemoryKeychain::new());
    let mut w = create_wallet(&wdir, CreateAuth::Keychain, &mut kc, T0).unwrap();
    let (store_id, slot_id) = (w.store_id(), w.slot_ids().unwrap()[0]);
    w.save_snapshot(b"erase-me", T0 + 1).unwrap();
    assert_eq!(erase_wallet(&wdir, &mut kc), Err(StorageError::InUse));
    drop(w);

    erase_wallet(&wdir, &mut kc).expect("erase succeeds");
    crate::tests_erase_recovery::assert_erased(&wdir);
    let pw_acct = pwslot_account(store_id, slot_id);
    assert!(kc
        .get(KeychainDomain::UnlockSecret, &pw_acct)
        .unwrap()
        .is_none());
    let floor = kc
        .get(KeychainDomain::VersionFloor, &floor_account(store_id))
        .unwrap()
        .unwrap();
    assert_eq!(u64::from_le_bytes(floor.as_bytes().try_into().unwrap()), 1);
}

fn assert_hook_zeroed(hook: ofw_secret::DropHook) {
    let snap = hook.lock().unwrap().take().expect("drop hook ran");
    assert!(snap.bytes.iter().all(|&b| b == 0));
}

fn secret_hook(
    w: &mut crate::wallet_session::OpenedWallet,
    key: &RecordKey,
) -> ofw_secret::DropHook {
    w.states
        .data
        .secrets
        .get_mut(key)
        .unwrap()
        .1
        .record_on_drop()
}

#[test]
fn lock_and_overwrite_wipe_active_state_key_and_scoped_secrets_via_drop_hook() {
    let dir = TestDir::new("lock");
    let (wdir, mut kc) = (dir.wallet(), MemoryKeychain::new());
    let mut w = create_wallet(&wdir, CreateAuth::Keychain, &mut kc, T0).unwrap();
    let key = RecordKey::parse("rpc.cookie").unwrap();
    w.put_secret(key.clone(), Secret::from_bytes(b"first-secret"), T0 + 1)
        .unwrap();
    let ov_hook = secret_hook(&mut w, &key);
    w.put_secret(key.clone(), Secret::from_bytes(b"second-secret"), T0 + 2)
        .unwrap();
    assert_hook_zeroed(ov_hook);

    let sec_hook = secret_hook(&mut w, &key);
    let key_hook = w.states.active_key_mut().unwrap().record_on_drop();
    w.lock();
    assert!(w.is_locked() && w.secret(&key).is_none());
    assert_eq!(w.save_snapshot(b"nope", T0 + 3), Err(StorageError::Locked));
    assert_hook_zeroed(sec_hook);
    assert_hook_zeroed(key_hook);
}

#[test]
fn prune_events_before_reclaims_section_budget_and_persists() {
    let dir = TestDir::new("prune");
    let (wdir, mut kc) = (dir.wallet(), MemoryKeychain::new());
    let mut w = create_wallet(&wdir, CreateAuth::Keychain, &mut kc, T0).unwrap();
    let topic = RecordKey::parse("sync.event").unwrap();
    let chunk = vec![0x33u8; 64 * 1024];
    let mut seqs = Vec::new();
    for i in 0..11 {
        seqs.push(
            w.append_event(topic.clone(), chunk.clone(), T0 + i)
                .unwrap(),
        );
    }
    assert_eq!(
        w.append_event(topic.clone(), chunk.clone(), T0 + 20),
        Err(StorageError::Format(crate::FormatError::LimitExceeded))
    );
    assert_eq!(w.prune_events_before(seqs[3], T0 + 21).unwrap(), 3);
    assert_eq!(w.events().len(), 8);
    let next_seq = w.append_event(topic, chunk, T0 + 22).unwrap();
    assert!(next_seq > *seqs.last().unwrap());
    drop(w);
    let reopened = open_with_keychain(&wdir, &mut kc, MissingFloor::Refuse).unwrap();
    assert_eq!(reopened.events().len(), 9);
}
