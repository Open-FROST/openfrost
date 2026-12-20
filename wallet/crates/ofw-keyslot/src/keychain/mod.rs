//! Native desktop keychain factors and their public item names.

mod adapter;
mod cleanup;
pub use adapter::{DesktopKeystore, Keychain};
pub(crate) use cleanup::KeychainCleanup;

use crate::entropy::{draw_array, Draw, Entropy, EntropyError};
use crate::format::{FactorEntry, FactorKind, FactorParams};
use crate::keys::{FactorOutput, Salt, SlotId, StoreId, KEY_LEN};
use crate::platform::KeyError;
use ofw_secret::Secret;
use subtle::ConstantTimeEq;

/// The public account and application tag of one desktop factor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeychainNames {
    account: String,
    tag: String,
}

impl KeychainNames {
    fn from_account(account: String) -> Self {
        let tag = format!("org.openfrost.wallet.{account}");
        Self { account, tag }
    }

    /// Returns the account name for the desktop keychain.
    pub fn account(&self) -> &str {
        &self.account
    }

    /// Returns the corresponding application tag.
    pub fn application_tag(&self) -> &str {
        &self.tag
    }
}

/// Builds both names using the full ids and the first eight salt bytes in lowercase hex.
pub fn keychain_names(store: StoreId, slot: SlotId, salt: Salt) -> KeychainNames {
    let account = format!(
        "ks.{}.{}.{}",
        store.to_hex(),
        slot.to_hex(),
        salt.salt8_hex()
    );
    KeychainNames::from_account(account)
}

/// Draws one desktop factor's public salt and its secret directly from the caller's entropy.
///
/// The caller stores only the secret in the keychain and only the entry in the keyring.
/// [`crate::Store::create`] and subsequent slot changes handle both passes of enrollment.
pub fn enroll_keychain(rng: &mut dyn Entropy) -> Result<(FactorEntry, Secret), EntropyError> {
    let entry = FactorEntry {
        kind: FactorKind::Keychain,
        salt: Salt::new(draw_array(rng, Draw::FactorSalt)?),
        params: FactorParams::None,
    };
    let mut secret = Secret::zeroed(KEY_LEN);
    let result = rng.fill(Draw::KeychainSecret, secret.as_mut_bytes());
    #[cfg(test)]
    ofw_secret::watch::watch(&mut secret);
    result?;
    // A successful call that left the destination untouched must never enroll a known key.
    if bool::from(secret.as_bytes().ct_eq(&[0; KEY_LEN])) {
        return Err(EntropyError);
    }
    Ok((entry, secret))
}

/// Takes ownership of the exact 32 bytes read from the keychain without copying them.
///
/// Only the authenticated slot wrap can tell whether a correctly sized value is right.
pub fn derive_keychain_output(secret: Secret) -> Result<FactorOutput, KeyError> {
    if secret.len() != KEY_LEN {
        return Err(KeyError::InvalidSecretLength);
    }
    Ok(FactorOutput::from_secret(secret))
}

#[cfg(test)]
pub(crate) mod fake;
#[cfg(test)]
mod round_trip;
#[cfg(test)]
mod tests;
