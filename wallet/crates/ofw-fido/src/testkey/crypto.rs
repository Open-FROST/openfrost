//! The fake key's side of PIN protocol 2, written straight on RustCrypto's crates so tests never
//! check this crate's code against itself.

use aes::Aes256;
use cbc::cipher::generic_array::GenericArray;
use cbc::cipher::{BlockDecryptMut, BlockEncryptMut, KeyIvInit};
use hkdf::Hkdf;
use hmac::{Hmac, Mac};
use p256::ecdsa::signature::Signer;
use p256::ecdsa::{Signature, SigningKey};
use p256::{ecdh, PublicKey, SecretKey};
use sha2::{Digest, Sha256};

pub(crate) fn hmac(key: &[u8], parts: &[&[u8]]) -> [u8; 32] {
    let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(key).unwrap();
    for part in parts {
        mac.update(part);
    }
    mac.finalize().into_bytes().into()
}

/// `decapsulate`: ECDH with the platform's point, then both HKDF calls.
pub(crate) fn shared(own: &SecretKey, platform: &PublicKey) -> [u8; 64] {
    // The fake key's scalar is a fixed test value, so its unguarded copy is harmless.
    #[expect(clippy::disallowed_methods)]
    let z = ecdh::diffie_hellman(own.to_nonzero_scalar(), platform.as_affine());
    let hkdf = Hkdf::<Sha256>::new(Some(&[0u8; 32]), z.raw_secret_bytes());
    let mut out = [0u8; 64];
    hkdf.expand(b"CTAP2 HMAC key", &mut out[..32]).unwrap();
    hkdf.expand(b"CTAP2 AES key", &mut out[32..]).unwrap();
    out
}

pub(crate) fn encrypt(shared: &[u8; 64], iv: [u8; 16], plaintext: &[u8]) -> Vec<u8> {
    let mut cipher = cbc::Encryptor::<Aes256>::new_from_slices(&shared[32..], &iv).unwrap();
    let mut out = iv.to_vec();
    for block in plaintext.chunks(16) {
        let mut block = GenericArray::clone_from_slice(block);
        cipher.encrypt_block_mut(&mut block);
        out.extend_from_slice(&block);
    }
    out
}

pub(crate) fn decrypt(shared: &[u8; 64], ciphertext: &[u8]) -> Option<Vec<u8>> {
    if ciphertext.len() < 16 || !ciphertext.len().is_multiple_of(16) {
        return None;
    }
    let (iv, body) = ciphertext.split_at(16);
    let mut cipher = cbc::Decryptor::<Aes256>::new_from_slices(&shared[32..], iv).unwrap();
    let mut out = Vec::new();
    for block in body.chunks(16) {
        let mut block = GenericArray::clone_from_slice(block);
        cipher.decrypt_block_mut(&mut block);
        out.extend_from_slice(&block);
    }
    Some(out)
}

pub(crate) fn sign(key: &SigningKey, parts: &[&[u8]]) -> Vec<u8> {
    let message: Vec<u8> = parts.concat();
    let signature: Signature = key.sign(&message);
    signature.to_der().as_bytes().to_vec()
}

pub(crate) fn sha256(data: &[u8]) -> [u8; 32] {
    Sha256::digest(data).into()
}
