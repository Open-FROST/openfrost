//! Public `UrEncoder` producing uppercase single-part and multipart UR strings.

use std::fmt::{self, Write as _};

use super::bytewords::push_minimal_upper;
use super::cbor::encode_bytes;
use super::fountain_encoder::{find_nominal_fragment_length, FountainEncoder, FountainPart};
use super::{
    UrEncodeError, UrType, MAX_FRAGMENTS, MAX_FRAGMENT_LEN, MAX_PAYLOAD_LEN, MIN_FRAGMENT_LEN,
};

enum EncoderMode {
    Single(String),
    Multi(FountainEncoder),
}

/// A `UrEncoder` turns one payload into uppercase UR strings for QR alphanumeric mode.
pub struct UrEncoder {
    ur_type: UrType,
    payload_len: usize,
    mode: EncoderMode,
}

impl fmt::Debug for UrEncoder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("UrEncoder")
            .field("ur_type", &self.ur_type)
            .field("payload_len", &self.payload_len)
            .field("fragment_count", &self.fragment_count())
            .finish()
    }
}

// Every part emitted at MAX_FRAGMENT_LEN (2,048) fits inside MAX_PART_LEN (4,296).
// Single-part worst case uses "UR:" (3), "frost-envelope" (14), "/" (1) and minimal Bytewords over
// 2,048 message bytes plus 4 CRC bytes, totaling 18 + 2 * 2,052 = 4,122 bytes.
// Multipart worst case uses prefix "UR:frost-envelope/65535-1024/" (29 bytes) plus canonical CBOR
// (1-byte array header, 3-byte seqNum up to 65,535, 3-byte seqLen up to 1,024, 5-byte messageLen
// up to 65,541, 5-byte checksum, 3-byte data header and 2,048 data bytes = 2,068 bytes). Adding
// the 4-byte Bytewords CRC gives 29 + 2 * 2,072 = 4,173 bytes, leaving 123 bytes below 4,296.
impl UrEncoder {
    /// Builds a UR encoder for `payload` under `ur_type` with a target fragment cap of
    /// `max_fragment_len`.
    ///
    /// A message that resolves to one fragment uses the static single-part UR form. Multi-fragment
    /// messages use the BCR-2024-001 fountain encoder. Matching `bc-ur`, the nominal fragment
    /// calculation can round a fragment above `max_fragment_len` when `max_fragment_len` sits near
    /// [`MIN_FRAGMENT_LEN`].
    pub fn new(
        ur_type: UrType,
        payload: &[u8],
        max_fragment_len: usize,
    ) -> Result<Self, UrEncodeError> {
        if payload.is_empty() {
            return Err(UrEncodeError::Empty);
        }
        if payload.len() > MAX_PAYLOAD_LEN {
            return Err(UrEncodeError::TooLarge);
        }
        if max_fragment_len < MIN_FRAGMENT_LEN {
            return Err(UrEncodeError::FragmentTooShort);
        }
        if max_fragment_len > MAX_FRAGMENT_LEN {
            return Err(UrEncodeError::FragmentTooLong);
        }
        let message = encode_bytes(payload);
        let mode = build_encoder_mode(ur_type.name(), &message, max_fragment_len)?;
        Ok(Self {
            ur_type,
            payload_len: payload.len(),
            mode,
        })
    }

    /// Reports whether the encoded message fits in one static UR part.
    pub fn is_single_part(&self) -> bool {
        matches!(self.mode, EncoderMode::Single(_))
    }

    /// Returns the number of fragments that make up one pass of the message.
    pub fn fragment_count(&self) -> usize {
        match &self.mode {
            EncoderMode::Single(_) => 1,
            EncoderMode::Multi(fountain) => fountain.seq_len(),
        }
    }

    /// Returns the next uppercase UR part string.
    ///
    /// A single-part encoder returns the same UR text on every call. A multipart encoder starts
    /// `seqNum` at 1 and restarts at 1 after 65,535 so `u16` readers keep decoding. Pure parts
    /// repeat after the restart, which every decoder accepts.
    pub fn next_part(&mut self) -> String {
        match &mut self.mode {
            EncoderMode::Single(text) => text.clone(),
            EncoderMode::Multi(fountain) => {
                // Restart after 65,535 so readers that store `seqNum` in a `u16` never fail.
                if fountain.seq_num() >= u32::from(u16::MAX) {
                    fountain.reset_seq_num();
                }
                let part = fountain.next_part();
                encode_multipart_ur(self.ur_type.name(), &part)
            }
        }
    }

    #[cfg(test)]
    pub(super) fn set_seq_num_for_test(&mut self, seq_num: u32) {
        if let EncoderMode::Multi(fountain) = &mut self.mode {
            fountain.set_seq_num_for_test(seq_num);
        }
    }
}

fn build_encoder_mode(
    type_name: &str,
    message: &[u8],
    max_fragment_len: usize,
) -> Result<EncoderMode, UrEncodeError> {
    if message.len() <= max_fragment_len {
        return Ok(EncoderMode::Single(encode_single_ur(type_name, message)));
    }
    let fragment_len =
        find_nominal_fragment_length(message.len(), MIN_FRAGMENT_LEN, max_fragment_len);
    let seq_len = message.len().div_ceil(fragment_len);
    // Matching bc-ur, a message that resolves to one fragment uses single-part UR syntax.
    if seq_len == 1 {
        return Ok(EncoderMode::Single(encode_single_ur(type_name, message)));
    }
    if seq_len > MAX_FRAGMENTS {
        return Err(UrEncodeError::TooManyFragments);
    }
    let fountain = FountainEncoder::with_fragment_len(message, fragment_len, 0);
    Ok(EncoderMode::Multi(fountain))
}

/// Formats one uppercase single-part UR string `UR:<TYPE>/<BYTEWORDS>`.
pub(super) fn encode_single_ur(type_name: &str, message_cbor: &[u8]) -> String {
    let mut out = String::with_capacity(4 + type_name.len() + (message_cbor.len() + 4) * 2);
    out.push_str("UR:");
    push_upper_ascii(&mut out, type_name);
    out.push('/');
    push_minimal_upper(&mut out, message_cbor);
    out
}

/// Formats one uppercase multipart UR string `UR:<TYPE>/<SEQNUM>-<SEQLEN>/<BYTEWORDS>`.
pub(super) fn encode_multipart_ur(type_name: &str, part: &FountainPart) -> String {
    let cbor = part.to_cbor();
    let mut out = String::with_capacity(24 + type_name.len() + (cbor.len() + 4) * 2);
    out.push_str("UR:");
    push_upper_ascii(&mut out, type_name);
    let _ = write!(out, "/{}-{}/", part.seq_num, part.seq_len);
    push_minimal_upper(&mut out, &cbor);
    out
}

fn push_upper_ascii(out: &mut String, text: &str) {
    for byte in text.bytes() {
        out.push(char::from(byte.to_ascii_uppercase()));
    }
}
