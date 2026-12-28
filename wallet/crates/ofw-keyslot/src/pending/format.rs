//! Hostile-input parser and canonical serializer for the `OFWPEND1` pending Enclave record.

use p256::PublicKey;
use sha2::{Digest, Sha256};

use super::tags::is_valid_tag;
use super::types::{
    PendingEntry, PendingError, PendingKind, PendingOrigin, PendingRecord, ZERO_POINT,
};
use crate::format::Platform;
use crate::keys::{StoreId, ID_LEN, POINT_LEN};

/// Eight-byte file magic at the start of every `enclave-pending` record.
pub const PENDING_MAGIC: [u8; 8] = *b"OFWPEND1";

/// Byte length of the fixed header before the entries (`8 + 1 + 16 + 1 + 1`).
pub const PENDING_HEADER_LEN: usize = 27;

/// Byte length of the trailing SHA-256 integrity digest.
pub const PENDING_DIGEST_LEN: usize = 32;

/// Fixed byte overhead of one entry besides its variable-length tag (`kind + len + pk`).
pub const PENDING_ENTRY_FIXED_LEN: usize = 2 + POINT_LEN;

/// Minimum number of entries in a serialized record (an empty record is deleted instead).
pub const MIN_PENDING_ENTRIES: usize = 1;

/// Maximum number of entries in one pending Enclave key record.
pub const MAX_PENDING_ENTRIES: usize = 64;

/// Minimum byte length of an Enclave tag in a pending record entry.
pub const MIN_TAG_LEN: usize = 1;

/// Maximum byte length of an Enclave tag in a pending record entry.
pub const MAX_TAG_LEN: usize = 128;

/// Maximum accepted byte length of `enclave-pending` (`12,539` bytes).
pub const MAX_PENDING_LEN: usize = PENDING_HEADER_LEN
    + MAX_PENDING_ENTRIES * (PENDING_ENTRY_FIXED_LEN + MAX_TAG_LEN)
    + PENDING_DIGEST_LEN;

const _: () = assert!(MAX_PENDING_LEN == 12_539);

const PLATFORM_DESKTOP_CODE: u8 = 0x02;
#[cfg(feature = "mac-signer")]
const PLATFORM_MAC_SIGNER_CODE: u8 = 0x03;

const UNCOMPRESSED_POINT_PREFIX: u8 = 0x04;

impl PendingRecord {
    /// Builds and validates a canonical pending record, checking count, order, tags and keys.
    pub fn new(
        platform: Platform,
        store_id: StoreId,
        origin: PendingOrigin,
        entries: Vec<PendingEntry>,
    ) -> Result<Self, PendingError> {
        parse_platform_code(platform.code())?;
        if !(MIN_PENDING_ENTRIES..=MAX_PENDING_ENTRIES).contains(&entries.len()) {
            return Err(PendingError::BadEntryCount);
        }
        let mut prev: Option<&[u8]> = None;
        for entry in &entries {
            validate_entry(platform, store_id, entry, prev)?;
            prev = Some(entry.tag.as_bytes());
        }
        Ok(Self {
            platform,
            store_id,
            origin,
            entries,
        })
    }

    /// Parses and validates an untrusted `OFWPEND1` byte slice.
    pub fn parse(bytes: &[u8]) -> Result<Self, PendingError> {
        if bytes.len() > MAX_PENDING_LEN {
            return Err(PendingError::TooLarge);
        }
        if bytes.len() < PENDING_HEADER_LEN + PENDING_DIGEST_LEN {
            return Err(PendingError::Truncated);
        }
        let (body, want_digest) = bytes.split_at(bytes.len() - PENDING_DIGEST_LEN);
        if &body[..PENDING_MAGIC.len()] != PENDING_MAGIC.as_slice() {
            return Err(PendingError::BadMagic);
        }
        let actual: [u8; PENDING_DIGEST_LEN] = Sha256::digest(body).into();
        if actual.as_slice() != want_digest {
            return Err(PendingError::BadDigest);
        }
        parse_body(&body[PENDING_MAGIC.len()..])
    }

    /// Serializes this record in canonical `OFWPEND1` wire format with its trailing SHA-256 digest.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&PENDING_MAGIC);
        out.push(self.platform.code());
        out.extend_from_slice(self.store_id.as_bytes());
        out.push(self.origin.code());
        out.push(u8::try_from(self.entries.len()).expect("entry count fits in u8"));
        for entry in &self.entries {
            out.push(entry.kind.code());
            out.push(u8::try_from(entry.tag.len()).expect("tag len fits in u8"));
            out.extend_from_slice(entry.tag.as_bytes());
            out.extend_from_slice(&entry.pk);
        }
        let digest: [u8; PENDING_DIGEST_LEN] = Sha256::digest(&out).into();
        out.extend_from_slice(&digest);
        out
    }
}

fn parse_platform_code(code: u8) -> Result<Platform, PendingError> {
    match code {
        PLATFORM_DESKTOP_CODE => Ok(Platform::Desktop),
        #[cfg(feature = "mac-signer")]
        PLATFORM_MAC_SIGNER_CODE => Ok(Platform::MacSigner),
        _ => Err(PendingError::InvalidPlatform),
    }
}

fn parse_body(mut rest: &[u8]) -> Result<PendingRecord, PendingError> {
    let platform = parse_platform_code(take_u8(&mut rest)?)?;
    let store_bytes: [u8; ID_LEN] = take_slice(&mut rest, ID_LEN)?
        .try_into()
        .map_err(|_| PendingError::Truncated)?;
    let store_id = StoreId::new(store_bytes);
    let origin =
        PendingOrigin::from_code(take_u8(&mut rest)?).ok_or(PendingError::InvalidOrigin)?;
    let count = usize::from(take_u8(&mut rest)?);
    if !(MIN_PENDING_ENTRIES..=MAX_PENDING_ENTRIES).contains(&count) {
        return Err(PendingError::BadEntryCount);
    }
    let mut entries = Vec::with_capacity(count);
    let mut prev: Option<Vec<u8>> = None;
    for _ in 0..count {
        let entry = parse_entry(&mut rest, platform, store_id, prev.as_deref())?;
        prev = Some(entry.tag.as_bytes().to_vec());
        entries.push(entry);
    }
    if !rest.is_empty() {
        return Err(PendingError::TrailingBytes);
    }
    Ok(PendingRecord {
        platform,
        store_id,
        origin,
        entries,
    })
}

fn parse_entry(
    rest: &mut &[u8],
    platform: Platform,
    store_id: StoreId,
    prev: Option<&[u8]>,
) -> Result<PendingEntry, PendingError> {
    let kind = PendingKind::from_code(take_u8(rest)?).ok_or(PendingError::UnknownKind)?;
    let tag_len = usize::from(take_u8(rest)?);
    if !(MIN_TAG_LEN..=MAX_TAG_LEN).contains(&tag_len) {
        return Err(PendingError::BadTagLength);
    }
    let tag_bytes = take_slice(rest, tag_len)?;
    let pk: [u8; POINT_LEN] = take_slice(rest, POINT_LEN)?
        .try_into()
        .map_err(|_| PendingError::Truncated)?;
    let tag = core::str::from_utf8(tag_bytes)
        .map_err(|_| PendingError::InvalidTag)?
        .to_string();
    let entry = PendingEntry { kind, tag, pk };
    validate_entry(platform, store_id, &entry, prev)?;
    Ok(entry)
}

fn validate_entry(
    platform: Platform,
    store_id: StoreId,
    entry: &PendingEntry,
    prev: Option<&[u8]>,
) -> Result<(), PendingError> {
    if !(MIN_TAG_LEN..=MAX_TAG_LEN).contains(&entry.tag.len()) {
        return Err(PendingError::BadTagLength);
    }
    if !is_valid_tag(platform, store_id, &entry.tag) {
        return Err(PendingError::InvalidTag);
    }
    if let Some(prev_tag) = prev {
        match entry.tag.as_bytes().cmp(prev_tag) {
            core::cmp::Ordering::Equal => return Err(PendingError::DuplicateTag),
            core::cmp::Ordering::Less => return Err(PendingError::UnsortedTags),
            core::cmp::Ordering::Greater => {}
        }
    }
    match entry.kind {
        PendingKind::Created if entry.pk != ZERO_POINT => Err(PendingError::NonZeroCreatedKey),
        PendingKind::Retiring => validate_retiring_pk(&entry.pk),
        PendingKind::Created => Ok(()),
    }
}

fn validate_retiring_pk(pk: &[u8; POINT_LEN]) -> Result<(), PendingError> {
    if pk[0] != UNCOMPRESSED_POINT_PREFIX || PublicKey::from_sec1_bytes(pk).is_err() {
        return Err(PendingError::InvalidRetiringKey);
    }
    Ok(())
}

fn take_u8(rest: &mut &[u8]) -> Result<u8, PendingError> {
    let (&first, tail) = rest.split_first().ok_or(PendingError::Truncated)?;
    *rest = tail;
    Ok(first)
}

fn take_slice<'a>(rest: &mut &'a [u8], len: usize) -> Result<&'a [u8], PendingError> {
    let (head, tail) = rest.split_at_checked(len).ok_or(PendingError::Truncated)?;
    *rest = tail;
    Ok(head)
}
