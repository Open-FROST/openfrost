use super::Run;
use crate::testing::InfoSpec;
use crate::{FidoError, UvSetting};

/// Bends one `makeCredential` answer and returns the enrollment's error.
fn bent(bend: impl FnOnce(&mut Run)) -> FidoError {
    let mut run = Run::new(InfoSpec::pin_key());
    bend(&mut run);
    run.enroll(UvSetting::On).unwrap_err()
}

#[test]
fn refuses_a_wrong_rp_or_invalid_flags() {
    assert_eq!(
        bent(|r| r.key.faults.rp_hash = Some([1; 32])),
        FidoError::RpIdMismatch
    );
    assert_eq!(
        bent(|r| r.key.faults.clear_flags = 0x01),
        FidoError::NoUserPresence
    );
    assert_eq!(
        bent(|r| r.key.faults.clear_flags = 0x40),
        FidoError::AttestedData
    );
    assert_eq!(
        bent(|r| r.key.faults.clear_flags = 0x80),
        FidoError::NoExtensions
    );
    assert_eq!(
        bent(|r| r.key.faults.set_flags = 0x08),
        FidoError::BackupEligible
    );
    assert_eq!(
        bent(|r| r.key.faults.set_flags = 0x10),
        FidoError::BackupEligible
    );
}

#[test]
fn refuses_wrong_extensions_keys_and_credential_id_lengths() {
    assert_eq!(
        bent(|r| r.key.faults.hmac_created = Some(false)),
        FidoError::HmacSecret
    );
    assert_eq!(
        bent(|r| r.key.faults.cred_protect = Some(2)),
        FidoError::CredProtectMismatch
    );
    assert_eq!(
        bent(|r| r.key.faults.credential_alg = Some(-8)),
        FidoError::BadCredentialKey
    );
    assert_eq!(
        bent(|r| r.key.credential_id = Vec::new()),
        FidoError::BadCredentialId
    );
    assert_eq!(
        bent(|r| r.key.credential_id = vec![3; 1024]),
        FidoError::BadCredentialId
    );
}
