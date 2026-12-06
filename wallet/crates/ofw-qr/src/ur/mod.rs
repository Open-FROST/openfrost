//! This module encodes and decodes uniform resources (BCR-2020-005) with fountain-coded parts
//! (BCR-2024-001).
//!
//! Each message wraps its payload as one canonical CBOR byte string and carries a UR type. The
//! codec supports `ur:frost-envelope` for offline signing envelopes, and `ur:crypto-psbt` and
//! `ur:psbt` for Bitcoin PSBTs.

#[allow(dead_code)]
mod bitset;
#[allow(dead_code)]
mod bytewords;
#[allow(dead_code)]
mod cbor;
mod chooser;
mod crc32;
mod encoder;
#[allow(dead_code)]
mod fountain_encoder;
mod sampler;
mod xoshiro256;

#[cfg(test)]
mod tests_chooser;
#[cfg(test)]
mod tests_fountain;
#[cfg(test)]
mod tests_primitives;
#[cfg(test)]
mod tests_ur_vectors;

pub use encoder::UrEncoder;

use std::fmt;

/// This is the largest payload the codec accepts, matching the offline envelope limit.
pub const MAX_PAYLOAD_LEN: usize = 65_536;

/// This is the largest fragment count a multipart message may declare.
pub const MAX_FRAGMENTS: usize = 1_024;

/// This is the longest UR part text accepted, matching a version 40-L alphanumeric QR code.
pub const MAX_PART_LEN: usize = 4_296;

/// This is the shortest maximum fragment length the encoder accepts, matching the reference code.
pub const MIN_FRAGMENT_LEN: usize = 10;

/// A `UrType` identifies the payload format inside a uniform resource.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UrType {
    /// An OpenFROST offline signing envelope (`ur:frost-envelope`).
    FrostEnvelope,
    /// A Bitcoin PSBT under the version 1 registry name (`ur:crypto-psbt`).
    CryptoPsbt,
    /// A Bitcoin PSBT under the version 2 registry name (`ur:psbt`).
    Psbt,
}

impl UrType {
    /// Returns the lowercase wire name for this UR type.
    pub fn name(self) -> &'static str {
        match self {
            Self::FrostEnvelope => "frost-envelope",
            Self::CryptoPsbt => "crypto-psbt",
            Self::Psbt => "psbt",
        }
    }
}

/// A `UrEncodeError` explains why a payload could not start a UR encoder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UrEncodeError {
    /// The payload slice has zero bytes.
    Empty,
    /// The payload exceeds [`MAX_PAYLOAD_LEN`] bytes.
    TooLarge,
    /// The requested maximum fragment length is below [`MIN_FRAGMENT_LEN`].
    FragmentTooShort,
    /// Splitting the message at the requested fragment length exceeds [`MAX_FRAGMENTS`].
    TooManyFragments,
}

impl fmt::Display for UrEncodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("payload can't be empty"),
            Self::TooLarge => f.write_str("payload exceeds the 65536-byte limit"),
            Self::FragmentTooShort => f.write_str("fragment length is below the 10-byte minimum"),
            Self::TooManyFragments => f.write_str("payload exceeds the 1024-fragment limit"),
        }
    }
}

impl std::error::Error for UrEncodeError {}

/// A `UrError` explains why a scanned UR part was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UrError {
    /// The input exceeds [`MAX_PART_LEN`] bytes.
    TooLong,
    /// The input holds non-ASCII bytes or lacks the `ur:` scheme prefix.
    NotUr,
    /// The UR type uses valid characters outside the three supported types.
    UnknownType,
    /// The UR structure, sequence header, bytewords, padding or CBOR payload failed validation.
    Malformed,
    /// A bytewords CRC-32 or a reassembled message CRC-32 failed verification.
    BadChecksum,
}

impl fmt::Display for UrError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLong => f.write_str("UR part exceeds the 4296-byte limit"),
            Self::NotUr => f.write_str("input isn't an ASCII UR string"),
            Self::UnknownType => f.write_str("UR type isn't supported"),
            Self::Malformed => f.write_str("UR part is malformed"),
            Self::BadChecksum => f.write_str("UR checksum mismatch"),
        }
    }
}

impl std::error::Error for UrError {}

/// A `Progress` value reports how many fragments a multipart decoder has solved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    /// The count of message fragments known as simple parts.
    pub fragments_known: usize,
    /// The total fragment count declared by the active multipart message.
    pub fragments_total: usize,
}

/// A `UrMessage` holds a decoded UR type and its unwrapped payload bytes.
#[derive(Clone, PartialEq, Eq)]
pub struct UrMessage {
    /// The UR type declared by the decoded message.
    pub ur_type: UrType,
    /// The unwrapped raw payload bytes extracted from the canonical CBOR byte string.
    pub payload: Vec<u8>,
}

impl fmt::Debug for UrMessage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("UrMessage")
            .field("ur_type", &self.ur_type)
            .field("payload_len", &self.payload.len())
            .finish()
    }
}

/// A `Received` value reports the result of feeding one valid UR part to a decoder.
#[derive(Clone, PartialEq, Eq)]
pub enum Received {
    /// The multipart decoder needs more parts to finish the active message.
    Partial(Progress),
    /// The decoder finished a message and reset its internal state.
    Complete(UrMessage),
}

impl fmt::Debug for Received {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Partial(progress) => f.debug_tuple("Partial").field(progress).finish(),
            Self::Complete(message) => f.debug_tuple("Complete").field(message).finish(),
        }
    }
}
