//! This module defines certificate pins, trust policies and in-memory first-use pin storage.

#![forbid(unsafe_code)]

use std::collections::btree_map::Entry;
use std::collections::BTreeMap;
use std::fmt;
use std::hint::black_box;

use ofw_codec::hex;

use crate::{PeerCert, ServerName, TlsError};

/// `InvalidPinHex` is returned when hex text isn't 64 ASCII hex digits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidPinHex;

impl fmt::Display for InvalidPinHex {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a SHA-256 certificate pin needs exactly 64 hex digits")
    }
}

impl std::error::Error for InvalidPinHex {}

/// `PinKind` selects whether a pin hashes the full leaf certificate or its SPKI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PinKind {
    /// Hash the complete leaf certificate DER bytes.
    LeafSha256,
    /// Hash the leaf certificate `SubjectPublicKeyInfo` DER bytes.
    SpkiSha256,
}

/// `CertPin` holds a 32-byte SHA-256 fingerprint of a leaf certificate or its SPKI.
///
/// Equality compares all 32 digest bytes through a fixed-length XOR loop with a `black_box`
/// barrier. This barrier is best-effort against compiler optimizations. Certificate digests are
/// public identifiers rather than secret keys.
#[derive(Clone, Copy)]
pub enum CertPin {
    /// SHA-256 digest of the leaf certificate DER bytes.
    LeafSha256([u8; 32]),
    /// SHA-256 digest of the leaf certificate `SubjectPublicKeyInfo` DER bytes.
    SpkiSha256([u8; 32]),
}

impl CertPin {
    /// `from_cert` derives a pin of `kind` from a parsed [`PeerCert`].
    pub fn from_cert(cert: &PeerCert, kind: PinKind) -> Self {
        match kind {
            PinKind::LeafSha256 => Self::LeafSha256(cert.leaf_sha256()),
            PinKind::SpkiSha256 => Self::SpkiSha256(cert.spki_sha256()),
        }
    }

    /// `kind` returns whether this pin hashes the leaf certificate or its SPKI.
    pub fn kind(&self) -> PinKind {
        match self {
            Self::LeafSha256(_) => PinKind::LeafSha256,
            Self::SpkiSha256(_) => PinKind::SpkiSha256,
        }
    }

    /// `digest` returns the 32-byte SHA-256 digest.
    pub fn digest(&self) -> &[u8; 32] {
        match self {
            Self::LeafSha256(bytes) | Self::SpkiSha256(bytes) => bytes,
        }
    }

    /// `matches_cert` checks whether `cert` matches this pin without early exit.
    pub fn matches_cert(&self, cert: &PeerCert) -> bool {
        *self == Self::from_cert(cert, self.kind())
    }

    /// `verify_cert` checks `cert` against this pin and reports both actual digests on mismatch.
    ///
    /// # Errors
    ///
    /// A non-matching certificate gives [`TlsError::PinMismatch`].
    pub fn verify_cert(&self, cert: &PeerCert) -> Result<(), TlsError> {
        if self.matches_cert(cert) {
            return Ok(());
        }
        Err(TlsError::PinMismatch {
            expected: *self,
            actual_leaf_sha256: cert.leaf_sha256(),
            actual_spki_sha256: cert.spki_sha256(),
        })
    }

    /// `to_hex` formats the 32-byte digest as 64 lowercase hex digits.
    pub fn to_hex(&self) -> String {
        hex::encode(self.digest())
    }

    /// `from_hex` parses 64 ASCII hex digits into a pin of `kind`.
    ///
    /// # Errors
    ///
    /// Non-hex characters or any length other than 64 hex digits give [`InvalidPinHex`].
    pub fn from_hex(kind: PinKind, text: &str) -> Result<Self, InvalidPinHex> {
        if text.len() != 64 {
            return Err(InvalidPinHex);
        }
        let decoded = hex::decode(text).map_err(|_| InvalidPinHex)?;
        let digest: [u8; 32] = decoded.try_into().map_err(|_| InvalidPinHex)?;
        Ok(match kind {
            PinKind::LeafSha256 => Self::LeafSha256(digest),
            PinKind::SpkiSha256 => Self::SpkiSha256(digest),
        })
    }
}

impl PartialEq for CertPin {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::LeafSha256(a), Self::LeafSha256(b))
            | (Self::SpkiSha256(a), Self::SpkiSha256(b)) => ct_eq_32(a, b),
            _ => false,
        }
    }
}

impl Eq for CertPin {}

impl fmt::Debug for CertPin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            Self::LeafSha256(_) => "LeafSha256",
            Self::SpkiSha256(_) => "SpkiSha256",
        };
        write!(f, "CertPin::{name}({})", self.to_hex())
    }
}

/// `PinTarget` keys a recorded pin by canonical server name and TCP port.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PinTarget {
    /// This is the canonical server name.
    pub server: ServerName,
    /// This is the TCP port number.
    pub port: u16,
}

impl PinTarget {
    /// `new` builds a pin target from a validated server name and port.
    pub fn new(server: ServerName, port: u16) -> Self {
        Self { server, port }
    }
}

/// `PinStore` looks up and records first-use TLS certificate pins.
///
/// Implementations must refuse to overwrite an existing pin in [`PinStore::record_first_use`].
/// Error strings returned by a store appear in [`TlsError::PinStore`], so they must hold no
/// secrets.
pub trait PinStore {
    /// Returns the stored pin for `target`, or `None` when `target` hasn't been pinned.
    fn get_pin(&self, target: &PinTarget) -> Result<Option<CertPin>, String>;

    /// Records `pin` for `target` on first use and fails if `target` already has a pin.
    fn record_first_use(&mut self, target: &PinTarget, pin: CertPin) -> Result<(), String>;
}

/// `MemoryPinStore` keeps certificate pins in an ordered in-memory `BTreeMap`.
#[derive(Debug, Default, Clone)]
pub struct MemoryPinStore {
    pins: BTreeMap<PinTarget, CertPin>,
}

impl MemoryPinStore {
    /// `new` creates an empty in-memory pin store.
    pub fn new() -> Self {
        Self::default()
    }

    /// `replace_pin` explicitly sets or rotates the stored pin for `target`.
    pub fn replace_pin(&mut self, target: PinTarget, pin: CertPin) -> Option<CertPin> {
        self.pins.insert(target, pin)
    }

    /// `remove_pin` removes any stored pin for `target`.
    pub fn remove_pin(&mut self, target: &PinTarget) -> Option<CertPin> {
        self.pins.remove(target)
    }

    /// `len` returns how many targets are currently pinned.
    pub fn len(&self) -> usize {
        self.pins.len()
    }

    /// `is_empty` reports whether zero targets are currently pinned.
    pub fn is_empty(&self) -> bool {
        self.pins.is_empty()
    }
}

impl PinStore for MemoryPinStore {
    fn get_pin(&self, target: &PinTarget) -> Result<Option<CertPin>, String> {
        Ok(self.pins.get(target).copied())
    }

    fn record_first_use(&mut self, target: &PinTarget, pin: CertPin) -> Result<(), String> {
        match self.pins.entry(target.clone()) {
            Entry::Vacant(slot) => {
                slot.insert(pin);
                Ok(())
            }
            Entry::Occupied(_) => Err("a pin already exists for this target".to_owned()),
        }
    }
}

/// `TofuOutcome` reports what trust-on-first-use pinning did for a completed connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TofuOutcome {
    /// The connection used another trust policy instead of TOFU.
    NotApplicable,
    /// The peer certificate matched the previously recorded pin.
    Matched(CertPin),
    /// The peer certificate was pinned after the first completed handshake.
    PinnedFirstUse(CertPin),
}

/// `TrustPolicy` chooses how the TLS client verifies the peer certificate.
pub enum TrustPolicy<'a> {
    /// Verify the certificate chain and server name against the OS root store.
    SystemRoots,
    /// Verify the certificate chain and server name against only these DER root certificates.
    /// An empty slice always fails closed.
    CustomRoots(&'a [Vec<u8>]),
    /// Verify the certificate validity window and require an exact [`CertPin`] match.
    Pinned(CertPin),
    /// Pin the peer certificate on first completed handshake and require a match afterward.
    Tofu {
        /// This identifies the target server and port in `store`.
        target: PinTarget,
        /// This chooses leaf or SPKI hashing when pinning on first use.
        kind: PinKind,
        /// This stores and looks up recorded pins.
        store: &'a mut dyn PinStore,
    },
}

impl fmt::Debug for TrustPolicy<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SystemRoots => f.write_str("TrustPolicy::SystemRoots"),
            Self::CustomRoots(roots) => f
                .debug_tuple("TrustPolicy::CustomRoots")
                .field(&roots.len())
                .finish(),
            Self::Pinned(pin) => f.debug_tuple("TrustPolicy::Pinned").field(pin).finish(),
            Self::Tofu { target, kind, .. } => f
                .debug_struct("TrustPolicy::Tofu")
                .field("target", target)
                .field("kind", kind)
                .finish_non_exhaustive(),
        }
    }
}

/// Compares two 32-byte digests with a fixed-length XOR loop and a best-effort `black_box`.
fn ct_eq_32(a: &[u8; 32], b: &[u8; 32]) -> bool {
    let mut diff = 0u8;
    for index in 0..32 {
        diff |= a[index] ^ b[index];
    }
    black_box(diff) == 0
}
