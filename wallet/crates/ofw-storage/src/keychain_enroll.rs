//! The keychain unlock secret's staging item, its readback and its verified promotion.

#![forbid(unsafe_code)]

use ofw_keyslot::Password;
use ofw_secret::Secret;
use subtle::ConstantTimeEq;

use crate::entropy::{draw_unlock_secret, OsEntropy};
use crate::keychain::{KeychainBackend, KeychainDomain};
use crate::unlock::secret_32_to_password;
use crate::{KeychainError, StorageError};

/// A newly drawn unlock secret, its staging item and the passwords for both enrollment passes.
pub(crate) struct StagedSecret {
    /// The staging item's account name.
    pub(crate) account: String,
    /// The drawn secret, which the promoted item gets.
    pub(crate) secret: Secret,
    /// The password from the secret in memory, for enrollment's first pass.
    pub(crate) typed: Password,
    /// The password from the secret that the keychain gave back, for enrollment's second pass.
    pub(crate) retyped: Password,
}

/// Draws a secret, writes it to the directory's staging item and reads it back.
///
/// Design 24's enrollment step 5 reads the keychain secret back from the keychain. The second pass
/// thus proves that the item holds the slot's secret. A failed readback deletes the item.
pub(crate) fn stage_unlock_secret(
    account: String,
    kc: &mut dyn KeychainBackend,
) -> Result<StagedSecret, StorageError> {
    let secret = draw_unlock_secret(&mut OsEntropy)?;
    let typed = secret_32_to_password(&secret)?;
    kc.set(KeychainDomain::UnlockSecret, &account, secret.as_bytes())?;
    match read_back_password(kc, &account) {
        Ok(retyped) => Ok(StagedSecret {
            account,
            secret,
            typed,
            retyped,
        }),
        Err(err) => {
            let _ = kc.delete(KeychainDomain::UnlockSecret, &account);
            Err(err)
        }
    }
}

fn read_back_password(kc: &dyn KeychainBackend, account: &str) -> Result<Password, StorageError> {
    let read = kc
        .get(KeychainDomain::UnlockSecret, account)?
        .ok_or(StorageError::Keychain(KeychainError::NotFound))?;
    secret_32_to_password(&read)
}

/// Checks visibility while the record still protects rollback. A read cannot force a disk flush.
pub(crate) fn verify_live(
    kc: &dyn KeychainBackend,
    account: &str,
    secret: &Secret,
) -> Result<(), KeychainError> {
    let read = kc
        .get(KeychainDomain::UnlockSecret, account)?
        .ok_or(KeychainError::NotFound)?;
    if !bool::from(read.as_bytes().ct_eq(secret.as_bytes())) {
        return Err(KeychainError::InvalidData);
    }
    Ok(())
}

/// Verify promotion before attempting staging cleanup. Rollback handles a failed promotion.
pub(crate) fn promote_verified(
    kc: &mut dyn KeychainBackend,
    promoted: &str,
    staging: &str,
    secret: &Secret,
) -> Result<Option<KeychainError>, KeychainError> {
    kc.set(KeychainDomain::UnlockSecret, promoted, secret.as_bytes())?;
    verify_live(kc, promoted, secret)?;
    Ok(kc.delete(KeychainDomain::UnlockSecret, staging).err())
}
