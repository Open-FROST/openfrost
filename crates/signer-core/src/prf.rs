//! The device PRF derives the device keypair, share-encryption keys and nonce seeds from one
//! random [`DeviceSecret`].
//!
//! A Frostsnap device derives its share-encryption keys, nonce seeds and keypair from HMAC keys
//! burnt into eFuses. This signer has no eFuses, so a random 32-byte [`DeviceSecret`] stands in for
//! the eFuse keys. It is made once, sealed under the device password, and never changes. All the
//! derivations themselves are `frostsnap_core`'s, through [`DevicePrf`].

use frostsnap_core::device::DevicePrf;
use frostsnap_core::schnorr_fun::fun::{KeyPair, Scalar};
use hmac::{Hmac, Mac};
use rand::{CryptoRng, RngCore};
use sha2::Sha256;
use zeroize::Zeroize;

/// This is the domain the device keypair is derived under. It is frozen, because it decides every
/// signer's device id.
const KEYPAIR_DOMAIN: &str = "openfrost-device-keypair";

/// This is the length of a [`DeviceSecret`] in bytes.
pub const DEVICE_SECRET_LEN: usize = 32;

/// `DeviceSecret` is the device's root secret. It is wiped from memory when dropped.
pub struct DeviceSecret([u8; DEVICE_SECRET_LEN]);

impl DeviceSecret {
    /// `random` makes a new secret from a cryptographic RNG.
    pub fn random(rng: &mut (impl RngCore + CryptoRng)) -> Self {
        let mut bytes = [0u8; DEVICE_SECRET_LEN];
        rng.fill_bytes(&mut bytes);
        Self(bytes)
    }

    /// `from_bytes` wraps a secret's raw bytes, such as a secret read back from the state
    /// directory.
    pub fn from_bytes(bytes: [u8; DEVICE_SECRET_LEN]) -> Self {
        Self(bytes)
    }

    /// `as_bytes` returns the raw bytes, for sealing them to disk.
    pub(crate) fn as_bytes(&self) -> &[u8; DEVICE_SECRET_LEN] {
        &self.0
    }

    fn hmac(&self, message: &[&[u8]]) -> [u8; 32] {
        let mut mac = Hmac::<Sha256>::new_from_slice(&self.0).expect("HMAC takes any key length");
        for part in message {
            mac.update(part);
        }
        mac.finalize().into_bytes().into()
    }
}

impl Drop for DeviceSecret {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

impl core::fmt::Debug for DeviceSecret {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("DeviceSecret(..)")
    }
}

/// The PRF is HMAC-SHA256 keyed by the secret, over the concatenated message parts.
impl DevicePrf for DeviceSecret {
    fn prf(&mut self, message: &[&[u8]]) -> [u8; 32] {
        self.hmac(message)
    }
}

/// A shared reference gives the same PRF, so a borrowed secret can derive keys too.
impl DevicePrf for &DeviceSecret {
    fn prf(&mut self, message: &[&[u8]]) -> [u8; 32] {
        self.hmac(message)
    }
}

/// `device_keypair` derives the device's long-term keypair. Its public key is the signer's
/// `DeviceId`.
///
/// Frostsnap firmware derives its keypair in `device/src/flash/header.rs`, which only builds for
/// the ESP32, so the same pattern is followed here under this signer's own domain.
pub fn device_keypair(secret: &DeviceSecret) -> KeyPair {
    let mut prf = secret;
    let bytes = prf.prf_domain(KEYPAIR_DOMAIN, &[]);
    let scalar = Scalar::from_slice_mod_order(&bytes)
        .expect("32 bytes")
        .non_zero()
        .expect("a PRF output is never zero in practice");
    KeyPair::new(scalar)
}
