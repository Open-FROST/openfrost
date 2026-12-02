//! This module seals the state directory. It derives the key from the device password and the
//! board, and encrypts each file with authentication.
//!
//! Argon2id turns the device password and the directory's salt into a root key and a password
//! check. HMAC-SHA256 under the root key then mixes in the [`Binding`] (on a Raspberry Pi, the
//! board's serial number) to give the sealing key and a board check. Each file is
//! ChaCha20-Poly1305 under the sealing key, with a random 12-byte nonce stored in front, and the
//! file's name and format version as associated data. A file renamed onto another name, or
//! changed in any byte, fails to open.

use super::{write_atomic, Binding, OpenError};
use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use hmac::{Hmac, Mac};
use rand::{CryptoRng, RngCore};
use sha2::Sha256;
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use zeroize::Zeroizing;

/// The version of the state directory's format. It is bound into every sealed file. Version 2
/// added the board check.
pub(super) const FORMAT_VERSION: u8 = 2;
const HEADER_MAGIC: &[u8; 4] = b"OFSD";
const SALT_LEN: usize = 16;
const KEY_LEN: usize = 32;
const CHECK_LEN: usize = 32;
const NONCE_LEN: usize = 12;
const TAG_LEN: usize = 16;
const HEADER_LEN: usize = HEADER_MAGIC.len() + 1 + 3 * 4 + SALT_LEN + 2 * CHECK_LEN;
/// The root key is used only under these HMAC domains. They are frozen, because they decide every
/// sealing key.
const SEALING_KEY_DOMAIN: &[u8] = b"openfrost-sealing-key";
const BOARD_CHECK_DOMAIN: &[u8] = b"openfrost-board-check";

/// Argon2id's cost: 64 MiB of memory, 3 passes, 1 lane.
const KDF_MEMORY_KIB: u32 = 64 * 1024;
const KDF_PASSES: u32 = 3;
const KDF_LANES: u32 = 1;

/// The plain `header` file: what's needed to turn the device password into the sealing key.
pub(super) struct Header {
    memory_kib: u32,
    passes: u32,
    lanes: u32,
    salt: [u8; SALT_LEN],
    password_check: [u8; CHECK_LEN],
    board_check: [u8; CHECK_LEN],
}

impl Header {
    /// A header for a new directory, with a fresh salt, and the sealing key it gives.
    pub(super) fn create(
        password: &str,
        binding: &Binding,
        rng: &mut (impl RngCore + CryptoRng),
    ) -> (Self, SealingKey) {
        let mut salt = [0u8; SALT_LEN];
        rng.fill_bytes(&mut salt);
        let mut header = Header {
            memory_kib: KDF_MEMORY_KIB,
            passes: KDF_PASSES,
            lanes: KDF_LANES,
            salt,
            password_check: [0; CHECK_LEN],
            board_check: [0; CHECK_LEN],
        };
        let (root, password_check) = header.derive(password);
        let (key, board_check) = bind(&root, binding);
        header.password_check = password_check;
        header.board_check = board_check;
        (header, key)
    }

    /// The sealing key for `password` on the board `binding` names, or `WrongPassword`, or
    /// `OtherBoard`.
    pub(super) fn unlock(
        &self,
        password: &str,
        binding: &Binding,
    ) -> Result<SealingKey, OpenError> {
        let (root, password_check) = self.derive(password);
        // Anyone holding the header can test passwords against it offline anyway, at Argon2's
        // cost, so the comparison has nothing to hide.
        if password_check != self.password_check {
            return Err(OpenError::WrongPassword);
        }
        let (key, board_check) = bind(&root, binding);
        if board_check != self.board_check {
            return Err(OpenError::OtherBoard);
        }
        Ok(key)
    }

    /// The root key and the password check, from the device password through Argon2id.
    fn derive(&self, password: &str) -> (SealingKey, [u8; CHECK_LEN]) {
        let params = Params::new(
            self.memory_kib,
            self.passes,
            self.lanes,
            Some(KEY_LEN + CHECK_LEN),
        )
        .expect("the header's cost was checked when it was read");
        let mut output = Zeroizing::new([0u8; KEY_LEN + CHECK_LEN]);
        Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
            .hash_password_into(password.as_bytes(), &self.salt, output.as_mut())
            .expect("valid Argon2 parameters");
        let mut key = Zeroizing::new([0u8; KEY_LEN]);
        key.copy_from_slice(&output[..KEY_LEN]);
        let check = output[KEY_LEN..].try_into().expect("CHECK_LEN bytes");
        (key, check)
    }

    pub(super) fn to_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(HEADER_LEN);
        bytes.extend_from_slice(HEADER_MAGIC);
        bytes.push(FORMAT_VERSION);
        for value in [self.memory_kib, self.passes, self.lanes] {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        bytes.extend_from_slice(&self.salt);
        bytes.extend_from_slice(&self.password_check);
        bytes.extend_from_slice(&self.board_check);
        bytes
    }

    /// Reads a header, refusing any other format, and any cost other than the one this build
    /// writes: a tampered cost could ask Argon2id for terabytes, or for years of work.
    pub(super) fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let mut rest = bytes
            .strip_prefix(HEADER_MAGIC)?
            .strip_prefix(&[FORMAT_VERSION])?;
        let mut take = |len: usize| -> Option<&[u8]> {
            let (taken, tail) = rest.split_at_checked(len)?;
            rest = tail;
            Some(taken)
        };
        let mut word = || Some(u32::from_le_bytes(take(4)?.try_into().ok()?));
        let cost = (word()?, word()?, word()?);
        if cost != (KDF_MEMORY_KIB, KDF_PASSES, KDF_LANES) {
            return None;
        }
        let header = Header {
            memory_kib: cost.0,
            passes: cost.1,
            lanes: cost.2,
            salt: take(SALT_LEN)?.try_into().ok()?,
            password_check: take(CHECK_LEN)?.try_into().ok()?,
            board_check: take(CHECK_LEN)?.try_into().ok()?,
        };
        rest.is_empty().then_some(header)
    }
}

pub(super) type SealingKey = Zeroizing<[u8; KEY_LEN]>;

/// The sealing key and the board check, from the root key and the binding.
fn bind(root: &SealingKey, binding: &Binding) -> (SealingKey, [u8; CHECK_LEN]) {
    let key = Zeroizing::new(hmac(root, SEALING_KEY_DOMAIN, binding));
    (key, hmac(root, BOARD_CHECK_DOMAIN, binding))
}

fn hmac(key: &SealingKey, domain: &[u8], binding: &Binding) -> [u8; 32] {
    let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(key.as_ref()).expect("any length");
    mac.update(domain);
    mac.update(binding.as_bytes());
    mac.finalize().into_bytes().into()
}

/// Seals and opens the files of one state directory under its key.
pub(crate) struct Sealer {
    dir: PathBuf,
    cipher: ChaCha20Poly1305,
    /// Held for as long as anything can write to the directory: one signer per directory.
    _lock: File,
}

impl Sealer {
    pub(super) fn new(dir: &Path, key: SealingKey, lock: File) -> Self {
        Sealer {
            dir: dir.to_path_buf(),
            cipher: ChaCha20Poly1305::new(Key::from_slice(key.as_ref())),
            _lock: lock,
        }
    }

    pub(crate) fn dir(&self) -> &Path {
        &self.dir
    }

    /// Seals `plaintext` and writes it to `name`, atomically and durably.
    pub(crate) fn write(&self, name: &str, plaintext: &[u8]) -> io::Result<()> {
        let mut nonce = [0u8; NONCE_LEN];
        rand::rngs::OsRng.fill_bytes(&mut nonce);
        let aad = associated_data(name);
        let ciphertext = self
            .cipher
            .encrypt(Nonce::from_slice(&nonce), payload(&aad, plaintext))
            .map_err(|_| io::Error::other("sealing failed"))?;
        let mut sealed = nonce.to_vec();
        sealed.extend_from_slice(&ciphertext);
        write_atomic(&self.dir, name, &sealed)
    }

    /// The plaintext of `name`, or `Corrupt` if it is missing or doesn't open. Every file is
    /// written when the directory is made, so a missing file was deleted.
    pub(crate) fn read(&self, name: &str) -> Result<Zeroizing<Vec<u8>>, OpenError> {
        let sealed = match std::fs::read(self.dir.join(name)) {
            Ok(sealed) => sealed,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Err(OpenError::corrupt(name)),
            Err(e) => return Err(OpenError::Io(e)),
        };
        if sealed.len() < NONCE_LEN + TAG_LEN {
            return Err(OpenError::corrupt(name));
        }
        let (nonce, ciphertext) = sealed.split_at(NONCE_LEN);
        let aad = associated_data(name);
        self.cipher
            .decrypt(Nonce::from_slice(nonce), payload(&aad, ciphertext))
            .map(Zeroizing::new)
            .map_err(|_| OpenError::corrupt(name))
    }
}

fn payload<'a>(aad: &'a [u8], msg: &'a [u8]) -> Payload<'a, 'a> {
    Payload { msg, aad }
}

/// The associated data of a sealed file: its name, under this format version.
fn associated_data(name: &str) -> Vec<u8> {
    let mut aad = vec![FORMAT_VERSION];
    aad.extend_from_slice(name.as_bytes());
    aad
}
