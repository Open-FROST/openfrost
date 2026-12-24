use super::FactorId;
use crate::{
    change::ChangeCause,
    commit::Created,
    keys::POINT_LEN,
    keystore_calls::check_answer,
    pending::{merged_record, PendingEntry, PendingOrigin},
    CleanupError, Env, FactorOutput, KeyError, Keystore, Platform, StoreId,
};
use p256::{
    elliptic_curve::{
        hash2curve::{ExpandMsgXmd, GroupDigest},
        sec1::ToEncodedPoint,
    },
    NistP256, PublicKey,
};
use sha2::Sha256;

pub(super) type Point = [u8; POINT_LEN];

/// Access control for a new, non-exportable, device-only Secure Enclave key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnclaveRole {
    /// Require private-key use and the current biometric set for each agreement.
    TouchId,
    /// Non-biometric private key usage while unlocked, for rotating chip binding.
    #[cfg(feature = "mac-signer")]
    Binding,
}

/// A caller-owned adapter for P-256 Secure Enclave keys.
pub trait SecureEnclave {
    /// Insert a fresh key. Never overwrite a collision. An error leaves no new key.
    fn create(&mut self, tag: &str, role: EnclaveRole) -> Result<Point, KeyError>;

    /// Return the uncompressed public key without prompting. Report absence as [`KeyError::NotFound`].
    fn public_key(&mut self, tag: &str) -> Result<Point, KeyError>;

    /// Use only the key matching both tag and public key, checking the same handle used for ECDH.
    /// Write the raw x-coordinate directly into the wiped buffer and return its exact length.
    fn agree(
        &mut self,
        tag: &str,
        pk: &Point,
        peer: &Point,
        out: &mut [u8],
    ) -> Result<usize, KeyError>;

    /// Delete only the exact key identified by this tag and public key.
    fn delete(&mut self, tag: &str, pk: &Point) -> Result<(), KeyError>;
}

// RFC 9380 domain tags have no trailing separator.
const L_PEER: &[u8] = b"openfrost/keyslot/v1/touch-id-peer";

pub(super) fn peer(parts: &[&[u8]], domain: &[u8]) -> Result<Point, KeyError> {
    let point = NistP256::hash_from_bytes::<ExpandMsgXmd<Sha256>>(parts, &[domain])
        .map_err(|_| KeyError::Unavailable)?;
    point
        .to_affine()
        .to_encoded_point(false)
        .as_bytes()
        .try_into()
        .map_err(|_| KeyError::Unavailable)
}

impl FactorId {
    pub(super) fn touch_id(
        self,
        keys: &mut dyn Keystore,
        pk: Point,
        fill: u8,
    ) -> Result<FactorOutput, KeyError> {
        let peer = peer(
            &[
                self.store.as_bytes(),
                self.slot.as_bytes(),
                self.salt.as_bytes(),
            ],
            L_PEER,
        )?;
        let mut out = FactorOutput::zeroed();
        let tag = self.touch_id_tag();
        agree(keys, &tag, Some(pk), &peer, out.as_mut_bytes(), fill)?;
        Ok(out)
    }
}

/// Agrees with the key under `tag` and returns its public key, which must be `pinned` when given.
pub(super) fn agree(
    keys: &mut dyn Keystore,
    tag: &str,
    pinned: Option<Point>,
    peer: &Point,
    out: &mut [u8],
    fill: u8,
) -> Result<Point, KeyError> {
    let adapter = keys.enclave().ok_or(KeyError::Unavailable)?;
    let pk = adapter.public_key(tag)?;
    if pinned.is_some_and(|pinned| pinned != pk) || PublicKey::from_sec1_bytes(&pk).is_err() {
        return Err(KeyError::Voided);
    }
    out.fill(fill);
    if adapter.agree(tag, &pk, peer, out)? != out.len() {
        return Err(KeyError::InvalidSecretLength);
    }
    check_answer(out)?;
    Ok(pk)
}

pub(crate) struct EnclaveKey {
    pub(crate) tag: String,
    pub(super) pk: Point,
}

impl EnclaveKey {
    pub(crate) fn create(
        env: &mut Env<'_>,
        platform: Platform,
        store_id: StoreId,
        origin: PendingOrigin,
        tag: String,
        role: EnclaveRole,
        created: &mut Created,
    ) -> Result<Point, ChangeCause> {
        if env.keystore.enclave().is_none() {
            return Err(ChangeCause::Keystore(KeyError::Unavailable));
        }
        let entry = PendingEntry::created(tag.clone());
        let record = merged_record(env.root, platform, store_id, origin, vec![entry])?;
        // Even a failed write can leave the new record on disk, so rollback settles from here on.
        created.pending = Some((platform, store_id));
        env.root
            .write_pending(&record.to_bytes())
            .map_err(ChangeCause::Io)?;
        let adapter = env
            .keystore
            .enclave()
            .ok_or(ChangeCause::Keystore(KeyError::Unavailable))?;
        let pk = adapter.create(&tag, role).map_err(ChangeCause::Keystore)?;
        // Roll back even a successful insertion that returned a malformed public point.
        created.enclave.push(Self { tag, pk });
        PublicKey::from_sec1_bytes(&pk).map_err(|_| ChangeCause::Keystore(KeyError::Voided))?;
        Ok(pk)
    }

    pub(crate) fn delete_verified(&self, keys: &mut dyn Keystore) -> Result<(), CleanupError> {
        let adapter = keys
            .enclave()
            .ok_or(CleanupError::Keystore(KeyError::Unavailable))?;
        match adapter.delete(&self.tag, &self.pk) {
            Ok(()) | Err(KeyError::NotFound) => {}
            Err(error) => return Err(CleanupError::Keystore(error)),
        }
        match adapter.public_key(&self.tag) {
            Err(KeyError::NotFound) => Ok(()),
            Ok(_) => Err(CleanupError::AliasStillPresent),
            Err(error) => Err(CleanupError::Keystore(error)),
        }
    }
}
