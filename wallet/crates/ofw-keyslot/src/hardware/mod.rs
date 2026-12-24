//! Platform operations used by enrollment and opening.

pub(crate) mod binding;
mod enclave;
#[cfg(test)]
pub(crate) mod fake;
mod retire;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_adapters;
#[cfg(test)]
mod tests_order;
#[cfg(test)]
mod tests_peer;
#[cfg(all(test, feature = "mac-signer"))]
mod tests_pin;

pub(crate) use enclave::EnclaveKey;
pub use enclave::{EnclaveRole, SecureEnclave};
pub(crate) use retire::Retired;

use crate::{
    FactorEntry, FactorKind, FactorOutput, FactorParams, FidoUv, Header, KeyError, KeyRole,
    Keystore, Platform, Salt, SecurityKeyParams, SlotId, StoreId, MAX_FIDO_CRED_ID_LEN,
    MIN_FIDO_CRED_ID_LEN, TRANSPORT_NFC, TRANSPORT_USB,
};
use p256::PublicKey;

/// Public inputs to one hardware factor. The platform selects the relying party and key namespace.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FactorId {
    /// Platform from the checked header.
    pub platform: Platform,
    /// Store identifier.
    pub store: StoreId,
    /// Slot identifier.
    pub slot: SlotId,
    /// The entry's full salt.
    pub salt: Salt,
}

impl FactorId {
    pub(crate) fn new(header: &Header, slot: SlotId, salt: Salt) -> Self {
        Self {
            platform: header.platform,
            store: header.store_id,
            slot,
            salt,
        }
    }

    /// Application tag for this Touch ID key.
    pub fn touch_id_tag(self) -> String {
        let names = crate::keychain_names(self.store, self.slot, self.salt);
        #[cfg(feature = "mac-signer")]
        if self.platform == Platform::MacSigner {
            return format!("org.openfrost.signer.{}", names.account());
        }
        names.application_tag().into()
    }

    pub(crate) fn output(
        self,
        keys: &mut dyn Keystore,
        entry: &FactorEntry,
        fill: u8,
    ) -> Result<FactorOutput, KeyError> {
        match &entry.params {
            FactorParams::SecurityKey(params) => {
                let adapter = keys.security_key().ok_or(KeyError::Unavailable)?;
                let output = adapter.assertion(self, params)?;
                crate::keystore_calls::check_answer(output.bytes())?;
                Ok(output)
            }
            FactorParams::TouchId { enclave_pk } => self.touch_id(keys, *enclave_pk, fill),
            FactorParams::None => {
                let alias = crate::factor_alias(self.slot, entry.kind, self.salt);
                let msg = crate::factor_message(self.store, self.slot, entry.kind, self.salt);
                let mut out = FactorOutput::zeroed();
                crate::keystore_calls::answer_checked(
                    keys,
                    &alias,
                    &msg,
                    out.as_mut_bytes(),
                    fill,
                )?;
                Ok(out)
            }
            _ => Err(KeyError::Unavailable),
        }
    }
}

/// Checks that `keys` has the adapter of every factor kind.
///
/// Callers run it before any key, credential, prompt or password derivation, so a missing adapter
/// never leaves work half done.
pub(crate) fn require_factor_adapters(
    keys: &mut dyn Keystore,
    kinds: impl IntoIterator<Item = FactorKind>,
) -> Result<(), KeyError> {
    for kind in kinds {
        let present = match kind {
            FactorKind::SecurityKey => keys.security_key().is_some(),
            FactorKind::TouchId => keys.enclave().is_some(),
            FactorKind::Keychain => keys.keychain().is_some(),
            FactorKind::PhonePin | FactorKind::Fingerprint | FactorKind::Password => true,
        };
        if !present {
            return Err(KeyError::Unavailable);
        }
    }
    Ok(())
}

/// Checks that `keys` can hold the chip binding key of `platform`.
pub(crate) fn require_binding_adapter(
    keys: &mut dyn Keystore,
    platform: Platform,
) -> Result<(), KeyError> {
    let needs_enclave = platform.is_signer() && platform != Platform::Phone;
    if needs_enclave && keys.enclave().is_none() {
        return Err(KeyError::Unavailable);
    }
    Ok(())
}

/// CTAP 2.1 operations implemented by the client in `ofw-fido`.
pub trait SecurityKey {
    /// Make one non-discoverable credential. Bound the id before copying any response.
    fn create(&mut self, id: FactorId, require_uv: bool) -> Result<SecurityKeyParams, KeyError>;

    /// Run a fresh exchange with the stored UV state and the salt derived from `id`.
    /// Return only the verified, decrypted 32-byte hmac-secret output.
    fn assertion(
        &mut self,
        id: FactorId,
        params: &SecurityKeyParams,
    ) -> Result<FactorOutput, KeyError>;
}

impl SecurityKeyParams {
    // A custom adapter must never feed unbounded data into slot encoding or the first assertion.
    pub(crate) fn valid_for(&self, require_uv: bool) -> bool {
        (MIN_FIDO_CRED_ID_LEN..=MAX_FIDO_CRED_ID_LEN).contains(&self.credential_id.len())
            && (self.uv != FidoUv::Off) == require_uv
            && self.transports != 0
            && self.transports & !(TRANSPORT_NFC | TRANSPORT_USB) == 0
            && PublicKey::from_sec1_bytes(&self.credential_pk).is_ok()
    }
}

/// Adds hardware factors to a phone keystore, desktop keychain or [`crate::NoKeystore`].
pub struct HardwareKeystore<'a> {
    /// Existing keystore for phone operations and native keychain items.
    pub base: &'a mut dyn Keystore,
    /// Optional CTAP client.
    pub security_key: Option<&'a mut dyn SecurityKey>,
    /// Optional Secure Enclave adapter.
    pub enclave: Option<&'a mut dyn SecureEnclave>,
}

impl Keystore for HardwareKeystore<'_> {
    fn security_key(&mut self) -> Option<&mut dyn SecurityKey> {
        self.security_key
            .as_mut()
            .map(|adapter| &mut **adapter as &mut dyn SecurityKey)
    }

    fn enclave(&mut self) -> Option<&mut dyn SecureEnclave> {
        self.enclave
            .as_mut()
            .map(|adapter| &mut **adapter as &mut dyn SecureEnclave)
    }

    fn keychain(&mut self) -> Option<&mut dyn crate::Keychain> {
        self.base.keychain()
    }

    fn create(&mut self, alias: &str, role: KeyRole) -> Result<(), KeyError> {
        self.base.create(alias, role)
    }

    fn answer(&mut self, alias: &str, message: &[u8], out: &mut [u8]) -> Result<(), KeyError> {
        self.base.answer(alias, message, out)
    }

    fn delete(&mut self, alias: &str) -> Result<(), KeyError> {
        self.base.delete(alias)
    }

    fn aliases(&mut self) -> Result<Vec<String>, KeyError> {
        self.base.aliases()
    }
}
