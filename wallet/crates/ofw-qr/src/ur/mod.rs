//! This module encodes and decodes uniform resources (BCR-2020-005) with fountain-coded parts
//! (BCR-2024-001).
//!
//! Each UR wraps a raw payload inside one canonical CBOR byte string. The encoder outputs
//! uppercase text so QR codes use alphanumeric mode. The decoder accepts uppercase, lowercase and
//! mixed case input.
//!
//! # Types
//!
//! The codec supports three UR types. `ur:frost-envelope` carries an OpenFROST offline envelope.
//! `ur:crypto-psbt` carries a Bitcoin PSBT under the older name, which BCR-2020-006 deprecates and
//! readers still accept. `ur:psbt` carries a Bitcoin PSBT under the current name in BCR-2020-006.
//!
//! # Limits
//!
//! [`MAX_PAYLOAD_LEN`] caps payloads at 65,536 bytes to match the offline envelope protocol limit.
//! [`MAX_FRAGMENTS`] caps multipart messages at 1,024 fragments so fixed bitsets track every part.
//! A 65,536-byte payload wraps to a 65,541-byte CBOR message. Because
//! `ceil(65,541 / 64) = 1,025`, that message needs fragments of at least 65 bytes. Any incoming
//! stream declaring more than [`MAX_FRAGMENTS`] fragments is refused with [`UrError::Malformed`].
//! [`MAX_PART_LEN`] caps scanned part text at 4,296 bytes, matching a version 40-L alphanumeric QR
//! code. [`MIN_FRAGMENT_LEN`] keeps encoder fragments at 10 bytes or longer, matching `bc-ur`.
//! [`MAX_FRAGMENT_LEN`] caps encoder fragments at 2,048 bytes so every emitted part fits
//! [`MAX_PART_LEN`].
//!
//! # Validation
//!
//! [`UrDecoder::receive`] checks each part in strict order and stops before doing extra work.
//!
//! 1. Refuse input longer than [`MAX_PART_LEN`] bytes with [`UrError::TooLong`].
//! 2. Refuse non-ASCII bytes or missing `ur:` scheme with [`UrError::NotUr`].
//! 3. Lower-case into one bounded buffer and require two or three non-empty slash components.
//! 4. Require type characters in `[a-z0-9-]`, then require one of the three supported types.
//! 5. Decode single parts from minimal Bytewords with CRC-32 and one canonical CBOR byte string.
//! 6. Decode multiparts from strict `<seqNum>-<seqLen>`, minimal Bytewords and 5-element CBOR.
//! 7. Verify zero padding, message CRC-32 and canonical CBOR byte-string unwrapping on completion.
//!
//! # State
//!
//! An invalid part leaves decoder state unchanged. Message identity is the tuple of type,
//! fragment count, message length, checksum and fragment length. A valid multipart part from
//! another message returns [`UrError::OtherMessage`] and keeps the active message. The decoder
//! tracks distinct `seqNum` values for one other message. Once [`SWITCH_AFTER_PARTS`] distinct
//! parts arrive without an active part, the decoder switches to the new message. Repeated copies
//! of a few static parts never trigger a switch. Any active part clears the pending switch. The
//! earlier foreign parts that counted toward a switch are dropped, while the eighth distinct part
//! starts the new scan. The new message then completes from the parts that follow, which a looping
//! animation repeats. A valid single-part UR, or a valid multipart part whose `seqLen` is 1,
//! completes immediately and leaves any active scan untouched. Multipart completion or reassembly
//! failure resets the decoder for the following scan.
//!
//! # Bounds
//!
//! The fountain decoder stores solved parts in a `BTreeMap<usize, Vec<u8>>` and mixed parts in a
//! `BTreeMap<FragmentSet, Vec<u8>>`. Each [`UrDecoder`] caps mixed parts at `4 * seqLen` (at most
//! 4,096 entries) and drops new entries once full. That cap bounds mixed fragment bytes near four
//! message sizes, up to 264 KiB. Solved fragments add up to one message size, around 66 KiB. Fixed
//! metadata adds substantial overhead at `seqLen = 1,024` on 64-bit targets, even for 1-byte
//! fragments. The alias sampler allocates 16 KiB (1,024 `f64` probabilities and 1,024 `usize`
//! aliases) on the first valid part. Up to 4,096 mixed entries hold 512 KiB of 128-byte
//! `FragmentSet` keys and 96 KiB of 24-byte `Vec` headers. Up to 1,024 solved entries hold 32 KiB
//! of keys and headers. With `BTreeMap` node slack (up to 2x at half occupancy), steady-state
//! memory reaches roughly 1.1 to 2.1 MiB. Rebuilding `mixed_parts` during peeling, the peeling
//! queue and final message reassembly can push peak memory to roughly 3 to 4 MiB before reset.
//!
//! # Sequence
//!
//! [`UrEncoder::next_part`] starts `seqNum` at 1 and restarts at 1 after 65,535 because some
//! readers parse `seqNum` as a `u16`. Pure parts repeat after the restart, which every decoder
//! accepts.
//!
//! # Determinism
//!
//! SHA-256 hashes public `(seqNum, checksum)` bytes to seed `Xoshiro256**` for the BCR-2024-001
//! part chooser. This deterministic seed is part of the wire format and is no source of
//! randomness.

mod bitset;
mod bytewords;
mod cbor;
mod chooser;
mod crc32;
mod decoder;
mod encoder;
mod fountain_decoder;
mod fountain_encoder;
mod parse;
mod part;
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

pub use decoder::UrDecoder;
pub use encoder::UrEncoder;
pub use part::{StreamKey, UrFragment, UrPart};

use std::fmt;

/// This is the largest payload the codec accepts, matching the offline envelope limit.
pub const MAX_PAYLOAD_LEN: usize = 65_536;

/// This is the largest fragment count a multipart message may declare.
pub const MAX_FRAGMENTS: usize = 1_024;

/// This is the longest UR part text accepted, matching a version 40-L alphanumeric QR code.
pub const MAX_PART_LEN: usize = 4_296;

/// This is the shortest maximum fragment length the encoder accepts, matching the reference code.
pub const MIN_FRAGMENT_LEN: usize = 10;

/// This is the longest maximum fragment length the encoder accepts so every emitted UR part fits
/// inside [`MAX_PART_LEN`].
pub const MAX_FRAGMENT_LEN: usize = 2_048;

/// Distinct valid parts of one other multipart message required to switch mid-scan.
pub const SWITCH_AFTER_PARTS: usize = 8;

/// A `UrType` identifies the payload format inside a uniform resource.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UrType {
    /// An OpenFROST offline envelope (`ur:frost-envelope`).
    FrostEnvelope,
    /// A Bitcoin PSBT under the older name, which BCR-2020-006 deprecates and readers still
    /// accept (`ur:crypto-psbt`).
    CryptoPsbt,
    /// A Bitcoin PSBT under the current name in BCR-2020-006 (`ur:psbt`).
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
    /// The requested maximum fragment length exceeds [`MAX_FRAGMENT_LEN`].
    FragmentTooLong,
    /// Splitting the message at the requested fragment length exceeds [`MAX_FRAGMENTS`].
    TooManyFragments,
}

impl fmt::Display for UrEncodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("payload can't be empty"),
            Self::TooLarge => f.write_str("payload exceeds the 65536-byte limit"),
            Self::FragmentTooShort => f.write_str("fragment length is below the 10-byte minimum"),
            Self::FragmentTooLong => f.write_str("fragment length exceeds the 2048-byte limit"),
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
    /// The UR structure, sequence header, Bytewords, padding or CBOR payload failed validation.
    Malformed,
    /// A Bytewords CRC-32 or a reassembled message CRC-32 failed verification.
    BadChecksum,
    /// A valid multipart part belongs to another message while a scan is in progress.
    OtherMessage,
}

impl fmt::Display for UrError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLong => f.write_str("UR part exceeds the 4296-byte limit"),
            Self::NotUr => f.write_str("input isn't an ASCII UR string"),
            Self::UnknownType => f.write_str("UR type isn't supported"),
            Self::Malformed => f.write_str("UR part is malformed"),
            Self::BadChecksum => f.write_str("UR checksum mismatch"),
            Self::OtherMessage => f.write_str("UR part belongs to another message"),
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

impl UrMessage {
    /// Fingerprint for recognizing repeated camera replies independent of fragmentation.
    /// Covers the lowercase UR type, a zero separator and the unwrapped payload.
    /// A match is useful for deduplication only. Validate the reply separately.
    pub fn fingerprint(&self) -> [u8; 32] {
        use sha2::{Digest, Sha256};
        let mut hash = Sha256::new();
        hash.update(self.ur_type.name().as_bytes());
        hash.update([0]);
        hash.update(&self.payload);
        hash.finalize().into()
    }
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
    /// The decoder finished a message. Multipart completion resets the active multipart state,
    /// while single-part and `seqLen` 1 completions leave any active scan untouched.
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
