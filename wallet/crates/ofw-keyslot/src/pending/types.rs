//! Public data types and errors for the `OFWPEND1` pending Enclave key record.

use core::fmt;

use super::tags::is_binding_tag;
use crate::format::Platform;
use crate::keys::{StoreId, POINT_LEN};

pub(super) const ORIGIN_CREATE: u8 = 0x01;
pub(super) const ORIGIN_CHANGE: u8 = 0x02;

pub(super) const KIND_CREATED: u8 = 0x01;
pub(super) const KIND_RETIRING: u8 = 0x02;

pub(super) const ZERO_POINT: [u8; POINT_LEN] = [0u8; POINT_LEN];

/// Whether the pending record was written during `Store::create` or a later change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PendingOrigin {
    /// Written by [`crate::Store::create`] while no keyring existed (`0x01`).
    Create,
    /// Written by a change on an existing store (`0x02`).
    Change,
}

impl PendingOrigin {
    pub(crate) const fn code(self) -> u8 {
        match self {
            Self::Create => ORIGIN_CREATE,
            Self::Change => ORIGIN_CHANGE,
        }
    }

    pub(super) const fn from_code(code: u8) -> Option<Self> {
        match code {
            ORIGIN_CREATE => Some(Self::Create),
            ORIGIN_CHANGE => Some(Self::Change),
            _ => None,
        }
    }
}

/// Whether a pending Enclave tag came from key creation or retirement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PendingKind {
    /// This root asked the Enclave for a new key under this tag (`0x01`); `pk` is all zero.
    Created,
    /// A keyring of this store named `(tag, pk)` (`0x02`); `pk` is an uncompressed P-256 point.
    Retiring,
}

impl PendingKind {
    pub(crate) const fn code(self) -> u8 {
        match self {
            Self::Created => KIND_CREATED,
            Self::Retiring => KIND_RETIRING,
        }
    }

    pub(super) const fn from_code(code: u8) -> Option<Self> {
        match code {
            KIND_CREATED => Some(Self::Created),
            KIND_RETIRING => Some(Self::Retiring),
            _ => None,
        }
    }
}

/// One entry in an `OFWPEND1` pending Enclave key record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingEntry {
    pub(super) kind: PendingKind,
    pub(super) tag: String,
    pub(super) pk: [u8; POINT_LEN],
}

impl PendingEntry {
    /// Constructs a `Created` (`0x01`) entry with 65 zero key bytes.
    pub fn created(tag: String) -> Self {
        Self {
            kind: PendingKind::Created,
            tag,
            pk: ZERO_POINT,
        }
    }

    /// Constructs a `Retiring` (`0x02`) entry naming `(tag, pk)`.
    pub fn retiring(tag: String, pk: [u8; POINT_LEN]) -> Self {
        Self {
            kind: PendingKind::Retiring,
            tag,
            pk,
        }
    }

    /// Returns whether this entry records a created or retiring key.
    pub const fn kind(&self) -> PendingKind {
        self.kind
    }

    /// Returns the Enclave application tag.
    pub fn tag(&self) -> &str {
        &self.tag
    }

    /// Returns the 65-byte key field (all zeros for `Created`, uncompressed P-256 for `Retiring`).
    pub const fn pk(&self) -> &[u8; POINT_LEN] {
        &self.pk
    }

    pub(crate) fn is_binding_tag(&self) -> bool {
        is_binding_tag(&self.tag)
    }
}

/// Redacted error returned when parsing or validating an `OFWPEND1` record fails.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PendingError {
    /// The input exceeds [`super::MAX_PENDING_LEN`].
    TooLarge,
    /// The input ended before the required header, entries or digest completed.
    Truncated,
    /// The 8-byte magic did not equal `OFWPEND1`.
    BadMagic,
    /// The trailing SHA-256 digest did not match the preceding bytes.
    BadDigest,
    /// The platform byte was neither Desktop (`0x02`) nor enabled Mac signer (`0x03`).
    InvalidPlatform,
    /// The origin byte was neither `0x01` nor `0x02`.
    InvalidOrigin,
    /// The entry count was outside `1..=64`.
    BadEntryCount,
    /// An entry carried an unknown kind byte.
    UnknownKind,
    /// An entry tag length was outside `1..=128`.
    BadTagLength,
    /// An entry tag was not ASCII or did not match the platform and store's exact tag grammar.
    InvalidTag,
    /// Entries were not strictly sorted by tag bytes ascending.
    UnsortedTags,
    /// The same tag appeared more than once.
    DuplicateTag,
    /// A `Created` (`0x01`) entry carried nonzero key bytes.
    NonZeroCreatedKey,
    /// A `Retiring` (`0x02`) entry did not carry an uncompressed P-256 point on the curve.
    InvalidRetiringKey,
    /// Extra bytes remained between the last entry and the trailing digest.
    TrailingBytes,
}

impl fmt::Display for PendingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::TooLarge => "pending record exceeds the maximum byte cap",
            Self::Truncated => "pending record is truncated",
            Self::BadMagic => "pending record has invalid magic bytes",
            Self::BadDigest => "pending record digest does not match",
            Self::InvalidPlatform => "pending record carries an unsupported platform",
            Self::InvalidOrigin => "pending record carries an invalid origin",
            Self::BadEntryCount => "pending record entry count is out of range",
            Self::UnknownKind => "pending record entry carries an unknown kind",
            Self::BadTagLength => "pending record tag length is out of range",
            Self::InvalidTag => "pending record tag does not match this platform and store",
            Self::UnsortedTags => "pending record entries are not sorted by tag",
            Self::DuplicateTag => "pending record repeats a tag",
            Self::NonZeroCreatedKey => "created pending entry carries nonzero public key bytes",
            Self::InvalidRetiringKey => "retiring pending entry carries an invalid P-256 point",
            Self::TrailingBytes => "pending record carries trailing bytes",
        })
    }
}

impl std::error::Error for PendingError {}

/// Parsed `OFWPEND1` pending Enclave key record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingRecord {
    pub(super) platform: Platform,
    pub(super) store_id: StoreId,
    pub(super) origin: PendingOrigin,
    pub(super) entries: Vec<PendingEntry>,
}

impl PendingRecord {
    /// Returns the record's target platform.
    pub const fn platform(&self) -> Platform {
        self.platform
    }

    /// Returns the store identifier this record belongs to.
    pub const fn store_id(&self) -> StoreId {
        self.store_id
    }

    /// Returns whether `Store::create` or a later change wrote this record.
    pub const fn origin(&self) -> PendingOrigin {
        self.origin
    }

    /// Returns the entries in canonical ascending tag order.
    pub fn entries(&self) -> &[PendingEntry] {
        &self.entries
    }
}
