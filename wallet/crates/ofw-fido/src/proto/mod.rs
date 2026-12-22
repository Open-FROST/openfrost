//! PIN/UV auth protocol 2 (CTAP 2.1 section 6.5.7): the platform's key agreement, the shared
//! secret, `encrypt`, `decrypt` and `authenticate`.

#[cfg(test)]
mod tests;

use aes::Aes256;
use cbc::cipher::generic_array::GenericArray;
use cbc::cipher::{BlockDecryptMut, BlockEncryptMut, KeyIvInit};
use core::fmt;
use hkdf::Hkdf;
use hmac::digest::FixedOutputReset;
use hmac::{Hmac, Mac};
use ofw_secret::Secret;
use p256::{ecdh, FieldBytes, PublicKey, SecretKey};
use sha2::Sha256;

use crate::entropy::{Draw, Entropy};
use crate::error::FidoError;
use crate::wipe::Wiped;

/// The PIN/UV auth protocol this crate speaks, in every command that names a protocol.
pub(crate) const PROTOCOL_TWO: u64 = 2;

/// Bytes of the IV that `encrypt` puts before each ciphertext, one AES block.
pub(crate) const IV_LEN: usize = 16;

/// Bytes of one AES block. Protocol 2 pads nothing, so every plaintext fills whole blocks.
pub(crate) const BLOCK_LEN: usize = 16;

/// Bytes of each half of the shared secret, and of a P-256 scalar.
pub(crate) const KEY_LEN: usize = 32;

/// Bytes of the shared secret: the HMAC key, then the AES key.
pub(crate) const SHARED_LEN: usize = 2 * KEY_LEN;

/// Bytes of a protocol 2 MAC, the whole HMAC-SHA-256 output.
pub(crate) const MAC_LEN: usize = 32;

// The entropy registry's lengths must equal protocol 2's sizes, so a change to either fails the
// build.
const _: () = assert!(IV_LEN == Draw::FidoIv.byte_len());
const _: () = assert!(KEY_LEN == Draw::FidoKeyAgreement.byte_len());

/// Draws a platform key may take before the exchange fails closed. A P-256 draw falls outside
/// the scalar range with probability below 2^-32, so four misses in a row mean a broken source.
pub(crate) const MAX_KEY_DRAWS: usize = 4;

const KDF_SALT: [u8; KEY_LEN] = [0; KEY_LEN];
const HMAC_KEY_INFO: &[u8] = b"CTAP2 HMAC key";
const AES_KEY_INFO: &[u8] = b"CTAP2 AES key";

type CbcEncrypt = cbc::Encryptor<Aes256>;
type CbcDecrypt = cbc::Decryptor<Aes256>;

/// The platform's key-agreement key for one exchange, dropped once the exchange has its shared
/// secret. `SecretKey` wipes its scalar on drop.
///
/// The field is private to this module, so no other module can name the `SecretKey`. Clippy bans
/// the `SecretKey` methods that copy or lend the scalar, but it can't ban the `From` impls that
/// copy the scalar into `NonZeroScalar`, `p256::Scalar` or `ecdsa::SigningKey`. Only this module
/// and its tests can reach those impls, and [`SharedSecret::agree`] is the one place in shipping
/// code that reads the scalar.
pub(crate) struct PlatformKey(SecretKey);

impl PlatformKey {
    /// Makes a platform key from a fixed test scalar, which isn't a secret.
    #[cfg(test)]
    pub(crate) fn fixed(scalar: &[u8]) -> Self {
        Self(SecretKey::from_slice(scalar).expect("a test scalar from 1 to n-1"))
    }
}

/// Draws the platform's key-agreement key for one exchange, by rejection sampling.
pub(crate) fn draw_platform_key(rng: &mut dyn Entropy) -> Result<PlatformKey, FidoError> {
    for _ in 0..MAX_KEY_DRAWS {
        let mut draw = Secret::zeroed(KEY_LEN);
        rng.fill(Draw::FidoKeyAgreement, draw.as_mut_bytes())?;
        if let Ok(key) = SecretKey::from_bytes(FieldBytes::from_slice(draw.as_bytes())) {
            return Ok(PlatformKey(key));
        }
    }
    Err(FidoError::Entropy)
}

/// The 64-byte shared secret of one exchange, wiped on drop.
pub(crate) struct SharedSecret(Secret);

impl fmt::Debug for SharedSecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SharedSecret(..)")
    }
}

impl SharedSecret {
    /// Runs ECDH between the platform's key and the key's point, then protocol 2's `kdf`. Returns
    /// the platform's public key too, made from the same guarded scalar, because
    /// `SecretKey::public_key` would copy the scalar out of any guard.
    pub(crate) fn agree(platform: &PlatformKey, peer: &PublicKey) -> (Self, PublicKey) {
        let mut scalar_guard = Wiped::new("NonZeroScalar");
        // The one shipping call that lifts the ban puts the scalar straight into its guard.
        #[expect(clippy::disallowed_methods)]
        let scalar = scalar_guard.put(platform.0.to_nonzero_scalar());
        let public = PublicKey::from_secret_scalar(scalar);
        let point = ecdh::diffie_hellman(&*scalar, peer.as_affine());
        (Self::from_z(point.raw_secret_bytes()), public)
    }

    /// `kdf(Z)`: two separate HKDF-SHA-256 calls, one per key, over one extract.
    pub(crate) fn from_z(z: &[u8]) -> Self {
        let mut secret = Secret::zeroed(SHARED_LEN);
        // Extract returns the PRK beside the keyed state, so one guard holds and wipes both.
        let mut guard = Wiped::new("PrkAndHkdf");
        let (_, hkdf) = guard.put(Hkdf::<Sha256>::extract(Some(&KDF_SALT), z));
        let (hmac_key, aes_key) = secret.as_mut_bytes().split_at_mut(KEY_LEN);
        hkdf.expand(HMAC_KEY_INFO, hmac_key)
            .expect("32 bytes fit HKDF-SHA-256");
        hkdf.expand(AES_KEY_INFO, aes_key)
            .expect("32 bytes fit HKDF-SHA-256");
        Self(secret)
    }

    fn hmac_key(&self) -> &[u8] {
        &self.0.as_bytes()[..KEY_LEN]
    }

    fn aes_key(&self) -> &[u8] {
        &self.0.as_bytes()[KEY_LEN..]
    }

    /// `encrypt`: a 16-byte IV from the entropy path, then AES-256-CBC with no padding.
    pub(crate) fn encrypt(
        &self,
        plaintext: &[u8],
        rng: &mut dyn Entropy,
    ) -> Result<Vec<u8>, FidoError> {
        let mut iv = [0u8; IV_LEN];
        rng.fill(Draw::FidoIv, &mut iv)?;
        Ok(self.encrypt_with_iv(&iv, plaintext))
    }

    /// `encrypt` with a given IV, which only [`SharedSecret::encrypt`] and the vector tests pass.
    pub(crate) fn encrypt_with_iv(&self, iv: &[u8; IV_LEN], plaintext: &[u8]) -> Vec<u8> {
        // Every caller passes 16 or 32 bytes. The message prints no length.
        assert!(
            plaintext.len().is_multiple_of(BLOCK_LEN),
            "protocol 2 encrypts whole blocks"
        );
        // The plaintext is secret, so it turns into ciphertext inside a wiping buffer.
        let mut buffer = Secret::from_bytes(plaintext);
        let mut cipher = CbcEncrypt::new_from_slices(self.aes_key(), iv)
            .expect("AES-256-CBC takes a 32-byte key and a 16-byte IV");
        for block in buffer.as_mut_bytes().chunks_exact_mut(BLOCK_LEN) {
            cipher.encrypt_block_mut(GenericArray::from_mut_slice(block));
        }
        let mut out = Vec::with_capacity(IV_LEN + plaintext.len());
        out.extend_from_slice(iv);
        out.extend_from_slice(buffer.as_bytes());
        out
    }

    /// `decrypt` into `out`, which must hold exactly the ciphertext's length less the IV.
    pub(crate) fn decrypt(
        &self,
        ciphertext: &[u8],
        out: &mut [u8],
        field: &'static str,
    ) -> Result<(), FidoError> {
        let Some((iv, body)) = ciphertext.split_at_checked(IV_LEN) else {
            return Err(FidoError::Malformed(field));
        };
        if body.len() != out.len() || !body.len().is_multiple_of(BLOCK_LEN) {
            return Err(FidoError::Malformed(field));
        }
        out.copy_from_slice(body);
        let mut cipher = CbcDecrypt::new_from_slices(self.aes_key(), iv)
            .expect("AES-256-CBC takes a 32-byte key and a 16-byte IV");
        for block in out.chunks_exact_mut(BLOCK_LEN) {
            cipher.decrypt_block_mut(GenericArray::from_mut_slice(block));
        }
        Ok(())
    }

    /// `authenticate` under the shared secret, which keys HMAC with its first 32 bytes.
    pub(crate) fn authenticate(&self, message: &[u8]) -> [u8; MAC_LEN] {
        authenticate(self.hmac_key(), message)
    }

    #[cfg(test)]
    pub(crate) fn bytes(&self) -> &[u8] {
        self.0.as_bytes()
    }

    #[cfg(test)]
    pub(crate) fn record_on_drop(&mut self) -> ofw_secret::DropHook {
        self.0.record_on_drop()
    }
}

/// `authenticate(key, message)`: HMAC-SHA-256, all 32 bytes, with the keyed state in a guard.
pub(crate) fn authenticate(key: &[u8], message: &[u8]) -> [u8; MAC_LEN] {
    let mut guard = Wiped::new("HmacSha256");
    let mac = guard.put(<Hmac<Sha256> as Mac>::new_from_slice(key).expect("HMAC takes any key"));
    mac.update(message);
    let mut out = [0u8; MAC_LEN];
    FixedOutputReset::finalize_into_reset(mac, GenericArray::from_mut_slice(&mut out));
    out
}
