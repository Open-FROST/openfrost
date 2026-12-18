//! `OFWS` v1 ChaCha20-Poly1305 whole-file sealer and unsealer operating in place inside [`Secret`].

#![forbid(unsafe_code)]

use chacha20poly1305::{AeadInPlace, ChaCha20Poly1305, Key, KeyInit, Nonce, Tag};
use ofw_keyslot::RekeyClock;
use ofw_secret::Secret;
use subtle::ConstantTimeEq;

use crate::codec::{decode_plaintext, encode_plaintext_into, measure_plaintext};
use crate::entropy::NONCE_LEN;
use crate::record::{WalletData, MAX_PLAINTEXT_BYTES};
use crate::{FormatError, StorageError};

const OFWS_MAGIC: &[u8; 4] = b"OFWS";
const OFWS_VERSION: u8 = 1;
const TAG_LEN: usize = 16;
const HEADER_LEN: usize = 4 + 1 + NONCE_LEN;
const ENVELOPE_OVERHEAD: usize = HEADER_LEN + TAG_LEN;
const AAD_PREFIX: &[u8; 11] = b"OFWS\x01state\x00";

fn build_aad(state_gen: u64) -> [u8; 19] {
    let mut aad = [0u8; 19];
    aad[..11].copy_from_slice(AAD_PREFIX);
    aad[11..].copy_from_slice(&state_gen.to_le_bytes());
    aad
}

/// Seals `data` into an `OFWS` v1 envelope in place inside a wiping [`Secret`] plaintext buffer.
pub(crate) fn seal_state(
    data: &WalletData,
    clock_override: Option<RekeyClock>,
    state_gen: u64,
    key: &[u8; 32],
    nonce: [u8; NONCE_LEN],
) -> Result<Vec<u8>, StorageError> {
    if bool::from(nonce.ct_eq(&[0u8; NONCE_LEN])) {
        return Err(StorageError::Entropy);
    }
    let pt_len = measure_plaintext(data, clock_override)?;
    let mut pt = Secret::try_with_capacity(pt_len).map_err(|_| FormatError::Capacity)?;
    encode_plaintext_into(data, clock_override, &mut pt)?;
    #[cfg(test)]
    ofw_secret::watch::watch(&mut pt);

    let aad = build_aad(state_gen);
    let cipher = ChaCha20Poly1305::new(Key::from_slice(key));
    let tag = cipher
        .encrypt_in_place_detached(Nonce::from_slice(&nonce), &aad, pt.as_mut_bytes())
        .map_err(|_| StorageError::AuthFailed)?;
    drop(cipher);
    let out = envelope(&nonce, pt.as_bytes(), tag.as_slice());
    drop(pt);
    Ok(out)
}

/// Frames a sealed body as `magic || version || nonce || ciphertext || tag`.
fn envelope(nonce: &[u8; NONCE_LEN], ct: &[u8], tag: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(ENVELOPE_OVERHEAD + ct.len());
    out.extend_from_slice(OFWS_MAGIC);
    out.push(OFWS_VERSION);
    out.extend_from_slice(nonce);
    out.extend_from_slice(ct);
    out.extend_from_slice(tag);
    out
}

struct EnvelopeParts<'a> {
    nonce: &'a [u8],
    ct: &'a [u8],
    tag: &'a [u8],
}

fn split_envelope(sealed: &[u8]) -> Result<EnvelopeParts<'_>, StorageError> {
    if sealed.len() < ENVELOPE_OVERHEAD {
        return Err(FormatError::TooShort.into());
    }
    if sealed.len() > ENVELOPE_OVERHEAD + MAX_PLAINTEXT_BYTES {
        return Err(FormatError::TooLarge.into());
    }
    if &sealed[..4] != OFWS_MAGIC {
        return Err(FormatError::BadMagic.into());
    }
    if sealed[4] != OFWS_VERSION {
        return Err(FormatError::UnsupportedVersion.into());
    }
    let nonce = &sealed[5..HEADER_LEN];
    if bool::from(nonce.ct_eq(&[0u8; NONCE_LEN])) {
        return Err(StorageError::AuthFailed);
    }
    let body_end = sealed.len() - TAG_LEN;
    Ok(EnvelopeParts {
        nonce,
        ct: &sealed[HEADER_LEN..body_end],
        tag: &sealed[body_end..],
    })
}

/// Unseals an `OFWS` v1 envelope in place inside a wiping [`Secret`] and decodes `OFWL` v1.
pub(crate) fn unseal_state(
    sealed: &[u8],
    state_gen: u64,
    key: &[u8; 32],
) -> Result<WalletData, StorageError> {
    let parts = split_envelope(sealed)?;
    let mut pt = Secret::try_with_capacity(parts.ct.len()).map_err(|_| FormatError::Capacity)?;
    pt.push_bytes(parts.ct).map_err(|_| FormatError::Capacity)?;
    #[cfg(test)]
    ofw_secret::watch::watch(&mut pt);

    let aad = build_aad(state_gen);
    let cipher = ChaCha20Poly1305::new(Key::from_slice(key));
    let res = cipher.decrypt_in_place_detached(
        Nonce::from_slice(parts.nonce),
        &aad,
        pt.as_mut_bytes(),
        Tag::from_slice(parts.tag),
    );
    drop(cipher);
    res.map_err(|_| StorageError::AuthFailed)?;
    let data = decode_plaintext(pt.as_bytes())?;
    drop(pt);
    Ok(data)
}

/// Fuzz entry point unsealing arbitrary bytes under `(state_gen, key)` and wiping all secrets.
#[cfg(feature = "fuzzing")]
pub fn fuzz_unseal_state(
    state_gen: u64,
    key: &[u8; 32],
    sealed: &[u8],
) -> Result<(), StorageError> {
    unseal_state(sealed, state_gen, key).map(|_| ())
}

/// Fuzz helper producing a valid empty `OFWS` v1 envelope for structured mutation fuzzing.
#[cfg(feature = "fuzzing")]
pub fn fuzz_seal_empty(
    state_gen: u64,
    key: &[u8; 32],
    nonce: [u8; NONCE_LEN],
) -> Result<Vec<u8>, StorageError> {
    let data = WalletData::new(RekeyClock::at_rekey(1_700_000_000, 19_675));
    seal_state(&data, None, state_gen, key, nonce)
}

/// Fuzz helper sealing arbitrary raw plaintext bytes inside a valid `OFWS` v1 AEAD envelope.
#[cfg(feature = "fuzzing")]
pub fn fuzz_seal_raw(
    state_gen: u64,
    key: &[u8; 32],
    nonce: [u8; NONCE_LEN],
    plaintext: &[u8],
) -> Vec<u8> {
    seal_raw_envelope(plaintext, state_gen, key, nonce)
}

#[cfg(any(test, feature = "fuzzing"))]
fn seal_raw_envelope(
    plaintext: &[u8],
    state_gen: u64,
    key: &[u8; 32],
    nonce: [u8; NONCE_LEN],
) -> Vec<u8> {
    let mut buf = plaintext.to_vec();
    let aad = build_aad(state_gen);
    let cipher = ChaCha20Poly1305::new(Key::from_slice(key));
    let tag = cipher
        .encrypt_in_place_detached(Nonce::from_slice(&nonce), &aad, &mut buf)
        .expect("encrypt raw test payload");
    let mut out = Vec::with_capacity(ENVELOPE_OVERHEAD + buf.len());
    out.extend_from_slice(OFWS_MAGIC);
    out.push(OFWS_VERSION);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&buf);
    out.extend_from_slice(tag.as_slice());
    out
}

/// Test-only helper sealing arbitrary raw plaintext bytes inside a valid `OFWS` v1 AEAD envelope.
#[cfg(test)]
pub(crate) fn seal_raw_plaintext_for_test(
    plaintext: &[u8],
    state_gen: u64,
    key: &[u8; 32],
    nonce: [u8; NONCE_LEN],
) -> Vec<u8> {
    seal_raw_envelope(plaintext, state_gen, key, nonce)
}
