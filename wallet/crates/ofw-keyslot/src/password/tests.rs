use ofw_codec::hex;

use super::{
    argon2id_into, derive_password_output, Password, PasswordError, MAX_PASSWORD_BYTE,
    MAX_PASSWORD_LEN, MIN_PASSWORD_BYTE, MIN_PASSWORD_LEN,
};
use crate::format::{PasswordParams, PINNED_ARGON2_MEMORY_KIB};
use crate::keys::Salt;
use crate::wipe::test_hooks;

#[test]
fn password_enforces_printable_ascii_and_min_length() {
    let mut pwd = Password::new();
    assert!(pwd.is_empty());
    assert_eq!(pwd.validate(), Err(PasswordError::TooShort));
    for bad in [0x00, 0x09, 0x0a, 0x0d, 0x1f, 0x7f, 0x80, 0xff] {
        assert_eq!(pwd.push(bad), Err(PasswordError::InvalidCharacter));
        assert!(pwd.is_empty());
    }
    assert_eq!(pwd.push(MIN_PASSWORD_BYTE), Ok(()));
    assert_eq!(pwd.push(MAX_PASSWORD_BYTE), Ok(()));
    for _ in 2..MIN_PASSWORD_LEN - 1 {
        pwd.push(b'a').expect("fits");
    }
    assert_eq!(pwd.len(), MIN_PASSWORD_LEN - 1);
    assert_eq!(pwd.validate(), Err(PasswordError::TooShort));
    pwd.push(b'z').expect("8th byte");
    assert_eq!(pwd.validate(), Ok(()));
}

#[test]
fn password_enforces_max_length_hides_debug_and_wipes_on_drop() {
    let mut pwd = Password::new();
    for _ in 0..MAX_PASSWORD_LEN {
        pwd.push(b'x').expect("up to 64");
    }
    assert_eq!(pwd.len(), MAX_PASSWORD_LEN);
    assert_eq!(pwd.push(b'y'), Err(PasswordError::TooLong));

    let shown = format!("{pwd:?}");
    assert_eq!(shown, "Password(..)");
    assert!(!shown.contains("xxx"));

    let hook = pwd.record_on_drop();
    drop(pwd);
    let snap = hook.lock().unwrap().take().expect("password dropped");
    assert_eq!(snap.len, 0);
    assert_eq!(snap.bytes, vec![0; MAX_PASSWORD_LEN]);
}

#[test]
fn password_from_bytes_validates_and_wipes() {
    assert_eq!(
        Password::from_bytes(b"short77").unwrap_err(),
        PasswordError::TooShort
    );
    assert_eq!(
        Password::from_bytes(b"goodpass\n").unwrap_err(),
        PasswordError::InvalidCharacter
    );
    assert_eq!(
        Password::from_bytes(&[b'a'; 65]).unwrap_err(),
        PasswordError::TooLong
    );
    let pwd = Password::from_bytes(b"correct horse").expect("valid");
    assert_eq!(pwd.len(), 13);
}

#[test]
fn argon2id_matches_rfc_9106_vector_and_wipes_guarded_blocks() {
    // RFC 9106 Section 5.3 Argon2id test vector.
    let mut out = [0u8; 32];
    test_hooks::clear();
    argon2id_into(
        &[0x01; 32],
        &[0x02; 16],
        32,
        3,
        4,
        Some(&[0x03; 8]),
        Some(&[0x04; 12]),
        &mut out,
    )
    .expect("rfc 9106 vector");
    let events = test_hooks::take();
    assert!(events
        .iter()
        .any(|e| e.kind == "Argon2Blocks" && e.len == 32 && e.all_zero));
    assert_eq!(
        hex::encode(&out),
        "0d640df58d78766c08c037a34a8b53c9d01ef0452d75b65eb52520e96b01e659"
    );
}

#[test]
fn pinned_password_derivation_wipes_blocks_and_rejects_unlisted_params() {
    let pwd = Password::from_bytes(b"openfrost-wallet-password").expect("valid password");
    let salt = Salt::new([0x33; 32]);

    let bad_params = PasswordParams {
        passes: 1,
        ..PasswordParams::PINNED
    };
    assert_eq!(
        derive_password_output(&pwd, salt, bad_params).unwrap_err(),
        PasswordError::UnsupportedParams
    );

    test_hooks::clear();
    let mut out1 =
        derive_password_output(&pwd, salt, PasswordParams::PINNED).expect("pinned derive");
    let events = test_hooks::take();
    assert!(events.iter().any(|e| {
        e.kind == "Argon2Blocks" && e.len == PINNED_ARGON2_MEMORY_KIB as usize && e.all_zero
    }));

    let other_pwd = Password::from_bytes(b"openfrost-wallet-passworD").expect("valid");
    let out2 =
        derive_password_output(&other_pwd, salt, PasswordParams::PINNED).expect("second derive");
    assert_ne!(out1.bytes(), out2.bytes());

    let hook = out1.record_on_drop();
    drop(out1);
    assert_eq!(hook.lock().unwrap().take().unwrap().bytes, vec![0; 32]);
}
