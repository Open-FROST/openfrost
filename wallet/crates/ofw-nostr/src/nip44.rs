//! Original two-byte NIP-44 v2 framing. Invites use binary plaintext and raw
//! payloads. Channel events use UTF-8 and padded RFC 4648 Base64.

use crate::buffer::{Temporary, TemporaryScalar};
use crate::{Error, Random, Result};
use chacha20::{
    cipher::{KeyIvInit, StreamCipher},
    ChaCha20,
};
use hkdf::Hkdf;
use hmac::{Hmac, Mac};
use ofw_codec::base64;
use ofw_secret::Secret;
use secp256k1::{ecdh, Parity, SecretKey, XOnlyPublicKey};
use sha2::Sha256;

const VERSION: u8 = 2;
const NONCE: usize = 32;
const HEADER: usize = 1 + NONCE;
const MAC: usize = 32;
const LENGTH: usize = 2;
const BLOCK: usize = 32;
const SUBDIVISIONS: usize = 8;
const MIN_RAW: usize = HEADER + LENGTH + BLOCK + MAC;
const MAX_RAW: usize = HEADER + LENGTH + (1 << 16) + MAC;
const MIN_CONTENT: usize = MIN_RAW.div_ceil(3) * 4;
/// Maximum padded Base64 byte length of a NIP-44 v2 payload.
pub const MAX_CONTENT: usize = MAX_RAW.div_ceil(3) * 4;

const KEY_END: usize = 32;
const IV_END: usize = KEY_END + 12;
const EXPANDED: usize = IV_END + 32;

/// Wiping key storage for one NIP-44 conversation.
pub struct ConversationKey(pub(crate) Secret);
crate::redact!(ConversationKey);

impl ConversationKey {
    /// Use the channel's shared secret directly, without an extract step.
    pub fn from_bytes(key: &[u8; 32]) -> Self {
        Self(Secret::from_bytes(key))
    }

    /// Peer-to-peer NIP-44 takes the x coordinate before hashing.
    pub fn ecdh(secret: &[u8; 32], peer: &[u8; 32]) -> Result<Self> {
        let pk = XOnlyPublicKey::from_slice(peer).map_err(|_| Error::Key)?;
        let mut sk = SecretKey::from_slice(secret).map_err(|_| Error::Key)?;
        let point = {
            let key = TemporaryScalar(&mut sk);
            Temporary(ecdh::shared_secret_point(
                &pk.public_key(Parity::Even),
                key.0,
            ))
        };
        let prk = Temporary(Hkdf::<Sha256>::extract(Some(b"nip44-v2"), &point.0[..32]).0);
        Ok(Self(Secret::from_bytes(&prk.0)))
    }

    fn expand(&self, nonce: &[u8; NONCE]) -> Result<Secret> {
        let mut keys = Secret::zeroed(EXPANDED);
        Hkdf::<Sha256>::from_prk(self.0.as_bytes())
            .map_err(|_| Error::Key)?
            .expand(nonce, keys.as_mut_bytes())
            .map_err(|_| Error::Key)?;
        Ok(keys)
    }

    /// Encrypt up to 65,535 bytes. Section 4 applies a smaller send limit to events.
    pub fn encrypt(&self, plain: &[u8], rng: &mut Random<'_>) -> Result<Vec<u8>> {
        let len = u16::try_from(plain.len()).map_err(|_| Error::Limit)?;
        if len == 0 {
            return Err(Error::Limit);
        }
        let mut nonce = [0; NONCE];
        rng(&mut nonce).map_err(|_| Error::Entropy)?;
        let keys = self.expand(&nonce)?;
        let mut padded = Secret::zeroed(LENGTH + padded_len(plain.len()));
        let data = padded.as_mut_bytes();
        data[..LENGTH].copy_from_slice(&len.to_be_bytes());
        data[LENGTH..LENGTH + plain.len()].copy_from_slice(plain);
        crypt(&keys, data)?;
        let tag = authenticate(&keys, &nonce, data)?.finalize().into_bytes();
        let mut raw = Vec::with_capacity(HEADER + data.len() + MAC);
        raw.push(VERSION);
        raw.extend_from_slice(&nonce);
        raw.extend_from_slice(data);
        raw.extend_from_slice(&tag);
        Ok(raw)
    }

    /// Verify the version separately because the MAC starts at the nonce.
    pub fn decrypt(&self, raw: &[u8]) -> Result<Secret> {
        if !(MIN_RAW..=MAX_RAW).contains(&raw.len()) {
            return Err(Error::Payload);
        }
        if raw[0] != VERSION {
            return Err(Error::UnsupportedVersion);
        }
        let nonce = raw[1..HEADER].try_into().map_err(|_| Error::Payload)?;
        let keys = self.expand(nonce)?;
        let (data, tag) = raw[HEADER..].split_at(raw.len() - HEADER - MAC);
        authenticate(&keys, nonce, data)?
            .verify_slice(tag)
            .map_err(|_| Error::Payload)?;
        let mut plain = Secret::from_bytes(data);
        crypt(&keys, plain.as_mut_bytes())?;
        unpad(plain.as_bytes())
    }

    /// Check the textual framing, authenticate, decrypt and validate UTF-8.
    pub fn decrypt_text(&self, content: &str) -> Result<Secret> {
        if content.starts_with('#') {
            return Err(Error::UnsupportedVersion);
        }
        if !(MIN_CONTENT..=MAX_CONTENT).contains(&content.len()) {
            return Err(Error::Limit);
        }
        let raw = base64::decode(content).map_err(|_| Error::Payload)?;
        let plain = self.decrypt(&raw)?;
        std::str::from_utf8(plain.as_bytes()).map_err(|_| Error::Payload)?;
        Ok(plain)
    }
}

fn crypt(keys: &Secret, data: &mut [u8]) -> Result<()> {
    let k = keys.as_bytes();
    let mut cipher =
        ChaCha20::new_from_slices(&k[..KEY_END], &k[KEY_END..IV_END]).map_err(|_| Error::Key)?;
    cipher.try_apply_keystream(data).map_err(|_| Error::Payload)
}

fn authenticate(keys: &Secret, nonce: &[u8], ciphertext: &[u8]) -> Result<Hmac<Sha256>> {
    let mut mac =
        Hmac::<Sha256>::new_from_slice(&keys.as_bytes()[IV_END..]).map_err(|_| Error::Key)?;
    mac.update(nonce);
    mac.update(ciphertext);
    Ok(mac)
}

// Inputs come from the two-byte length field.
fn padded_len(len: usize) -> usize {
    let chunk = BLOCK.max(len.next_power_of_two() / SUBDIVISIONS);
    len.div_ceil(chunk) * chunk
}

fn unpad(data: &[u8]) -> Result<Secret> {
    let (size, body) = data.split_first_chunk::<LENGTH>().ok_or(Error::Payload)?;
    let len = usize::from(u16::from_be_bytes(*size));
    if len == 0 || body.len() != padded_len(len) || body[len..].iter().any(|&b| b != 0) {
        return Err(Error::Payload);
    }
    Ok(Secret::from_bytes(&body[..len]))
}

#[cfg(test)]
#[path = "nip44_tests.rs"]
mod tests;
