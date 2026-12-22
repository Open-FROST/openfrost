use super::*;
use crate::fakes::ScriptedEntropy;
use crate::keys::{ID_LEN, SALT_LEN};
use ofw_secret::{watch, DropSnapshot};

const SAMPLE: [u8; KEY_LEN] = [0xab; KEY_LEN];

#[test]
fn keychain_names_take_both_full_ids_and_only_the_first_eight_salt_bytes() {
    let store = StoreId::new(std::array::from_fn(|i| i as u8));
    let slot = SlotId::new(std::array::from_fn(|i| 0xff - i as u8));
    let mut salt = std::array::from_fn(|i| 0xa0 + i as u8);
    let names = keychain_names(store, slot, Salt::new(salt));
    let account =
        "ks.000102030405060708090a0b0c0d0e0f.fffefdfcfbfaf9f8f7f6f5f4f3f2f1f0.a0a1a2a3a4a5a6a7";
    assert_eq!(names.account(), account);
    assert_eq!(
        names.application_tag(),
        format!("org.openfrost.wallet.{account}")
    );
    salt[8..].fill(0);
    assert_eq!(names, keychain_names(store, slot, Salt::new(salt)));
    assert_ne!(
        names,
        keychain_names(StoreId::new([0; ID_LEN]), slot, Salt::new(salt))
    );
}

fn wiped(snapshot: DropSnapshot, len: usize) {
    assert_eq!(snapshot.len, 0);
    assert_eq!(snapshot.bytes.len(), len);
    assert!(snapshot.bytes.iter().all(|b| *b == 0));
}

#[test]
fn keychain_enrollment_returns_a_bare_entry_and_the_unmodified_output() {
    let _checks = fake::watch_drops();
    let mut rng = ScriptedEntropy::new();
    rng.queue(Draw::FactorSalt, vec![0x12; SALT_LEN]);
    rng.queue(Draw::KeychainSecret, SAMPLE.to_vec());
    let (entry, secret) = enroll_keychain(&mut rng).unwrap();
    assert_eq!(entry.kind, FactorKind::Keychain);
    assert_eq!(entry.params, FactorParams::None);
    assert_eq!(entry.salt, Salt::new([0x12; SALT_LEN]));
    assert_eq!(
        rng.log(),
        &[
            (Draw::FactorSalt, SALT_LEN),
            (Draw::KeychainSecret, KEY_LEN)
        ]
    );
    assert_eq!(format!("{secret:?}"), "Secret(..)");
    let ptr = secret.as_bytes().as_ptr();
    let output = derive_keychain_output(secret).unwrap();
    assert_eq!(output.bytes().as_ptr(), ptr);
    assert!(output.bytes() == SAMPLE);
    assert_eq!(format!("{output:?}"), "FactorOutput(..)");
    drop(output);
    let saved = watch::take();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].before().len(), KEY_LEN);
    wiped(saved[0].after(), KEY_LEN);
}

#[test]
fn keychain_length_is_checked_before_wrapping_and_every_allocation_wipes() {
    for len in [0, 1, KEY_LEN - 1, KEY_LEN, KEY_LEN + 1, 4096] {
        let mut secret = Secret::zeroed(len);
        secret.as_mut_bytes().fill(0xac);
        let hook = secret.record_on_drop();
        let result = derive_keychain_output(secret);
        if len == KEY_LEN {
            drop(result.unwrap());
        } else {
            let err = result.unwrap_err();
            assert_eq!(err, KeyError::InvalidSecretLength);
            assert_eq!(format!("{err:?}"), "InvalidSecretLength");
        }
        wiped(hook.lock().unwrap().take().unwrap(), len);
    }
}

struct Partial;

impl Entropy for Partial {
    fn fill(&mut self, draw: Draw, out: &mut [u8]) -> Result<(), EntropyError> {
        if draw == Draw::FactorSalt {
            out.fill(0x23);
            return Ok(());
        }
        assert_eq!(draw, Draw::KeychainSecret);
        out[..KEY_LEN / 2].fill(0xab);
        Err(EntropyError)
    }
}

#[test]
fn keychain_failed_draw_wipes_partial_bytes_and_returns_no_factor() {
    let _checks = fake::watch_drops();
    assert_eq!(enroll_keychain(&mut Partial).unwrap_err(), EntropyError);
    let saved = watch::take();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].before().len(), KEY_LEN);
    wiped(saved[0].after(), KEY_LEN);
    let mut rng = ScriptedEntropy::new();
    rng.fail_next();
    assert_eq!(enroll_keychain(&mut rng).unwrap_err(), EntropyError);
    assert_eq!(rng.log(), &[(Draw::FactorSalt, SALT_LEN)]);
    assert!(watch::take().is_empty());
}

#[test]
fn keychain_unwritten_secret_fails_closed() {
    let _checks = fake::watch_drops();
    let mut rng = ScriptedEntropy::new();
    rng.queue(Draw::KeychainSecret, vec![0; KEY_LEN]);
    assert_eq!(enroll_keychain(&mut rng).unwrap_err(), EntropyError);
    let saved = watch::take();
    assert_eq!(saved.len(), 1);
    wiped(saved[0].after(), KEY_LEN);
}

#[test]
fn unobserved_keychain_calls_leave_no_drop_records() {
    watch::take();
    drop(enroll_keychain(&mut ScriptedEntropy::new()).unwrap());
    assert!(watch::take().is_empty());
}

struct PanicDuringDraw;

impl Entropy for PanicDuringDraw {
    fn fill(&mut self, draw: Draw, out: &mut [u8]) -> Result<(), EntropyError> {
        Partial
            .fill(draw, out)
            .expect("panic after writing a partial secret");
        Ok(())
    }
}

#[test]
fn keychain_partial_draw_wipes_during_unwind() {
    let _checks = fake::watch_drops();
    let panic = std::panic::catch_unwind(|| enroll_keychain(&mut PanicDuringDraw));
    assert!(panic.is_err());
    let drops = watch::take();
    assert_eq!(drops.len(), 1);
    wiped(drops[0].after(), KEY_LEN);
}

#[test]
fn native_factor_errors_use_platform_neutral_messages() {
    for (error, message) in [
        (KeyError::NotFound, "the requested key was not found"),
        (KeyError::Unavailable, "the key store is unavailable"),
        (
            KeyError::Cancelled,
            "the authentication prompt was cancelled",
        ),
    ] {
        assert_eq!(crate::OpenError::FactorKey(error).to_string(), message);
    }
}
