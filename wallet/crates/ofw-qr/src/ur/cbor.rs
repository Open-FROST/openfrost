//! Canonical CBOR subset for UR byte-string messages and multipart headers.

use std::fmt;

use super::{UrError, MAX_PAYLOAD_LEN};

const MAJOR_UINT: u8 = 0;
const MAJOR_BYTES: u8 = 2;
const ARRAY_LEN_5: u8 = 0x85;
const SMALL_MAX: u32 = 23;
const INFO_U8: u8 = 24;
const INFO_U16: u8 = 25;
const INFO_U32: u8 = 26;
const INFO_U64: u8 = 27;
/// Longest header for a 5-element part CBOR array (array byte, four u32s and byte-string length).
const MAX_PART_HEADER_LEN: usize = 26;

/// Longest CBOR byte-string header for a payload up to [`MAX_PAYLOAD_LEN`] (`0x5a` plus 4 bytes).
pub(super) const MAX_CBOR_HEADER_LEN: usize = 5;

/// Longest CBOR-wrapped UR message accepted by the decoder.
pub(super) const MAX_MESSAGE_LEN: usize = MAX_PAYLOAD_LEN + MAX_CBOR_HEADER_LEN;

/// Unpacked fields of a multipart UR CBOR array `[seqNum, seqLen, messageLen, checksum, data]`.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct RawPart {
    pub(super) seq_num: u32,
    pub(super) seq_len: u32,
    pub(super) message_len: u32,
    pub(super) checksum: u32,
    pub(super) data: Vec<u8>,
}

impl fmt::Debug for RawPart {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RawPart")
            .field("seq_num", &self.seq_num)
            .field("seq_len", &self.seq_len)
            .field("message_len", &self.message_len)
            .field("checksum", &self.checksum)
            .field("data_len", &self.data.len())
            .finish()
    }
}

fn encode_head(out: &mut Vec<u8>, major: u8, value: u64) {
    let prefix = major << 5;
    if value <= u64::from(SMALL_MAX) {
        out.push(prefix | (value as u8));
    } else if value <= u64::from(u8::MAX) {
        out.push(prefix | INFO_U8);
        out.push(value as u8);
    } else if value <= u64::from(u16::MAX) {
        out.push(prefix | INFO_U16);
        out.extend_from_slice(&(value as u16).to_be_bytes());
    } else if value <= u64::from(u32::MAX) {
        out.push(prefix | INFO_U32);
        out.extend_from_slice(&(value as u32).to_be_bytes());
    } else {
        out.push(prefix | INFO_U64);
        out.extend_from_slice(&value.to_be_bytes());
    }
}

/// Wraps `payload` in one canonical CBOR byte string.
pub(super) fn encode_bytes(payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(payload.len().saturating_add(MAX_CBOR_HEADER_LEN));
    encode_head(&mut out, MAJOR_BYTES, payload.len() as u64);
    out.extend_from_slice(payload);
    out
}

fn decode_canonical_head(input: &[u8], expected_major: u8) -> Result<(u32, &[u8]), UrError> {
    let (&first, rest) = input.split_first().ok_or(UrError::Malformed)?;
    if (first >> 5) != expected_major {
        return Err(UrError::Malformed);
    }
    match first & 0x1f {
        info @ 0..=23 => Ok((u32::from(info), rest)),
        INFO_U8 => decode_u8_arg(rest),
        INFO_U16 => decode_u16_arg(rest),
        INFO_U32 => decode_u32_arg(rest),
        // Values over u32::MAX, reserved markers and indefinite lengths are refused.
        _ => Err(UrError::Malformed),
    }
}

fn decode_u8_arg(rest: &[u8]) -> Result<(u32, &[u8]), UrError> {
    let (&byte, tail) = rest.split_first().ok_or(UrError::Malformed)?;
    let value = u32::from(byte);
    if value <= SMALL_MAX {
        return Err(UrError::Malformed);
    }
    Ok((value, tail))
}

fn decode_u16_arg(rest: &[u8]) -> Result<(u32, &[u8]), UrError> {
    let Some((head, tail)) = rest.split_at_checked(2) else {
        return Err(UrError::Malformed);
    };
    let value = u32::from(u16::from_be_bytes([head[0], head[1]]));
    if value <= u32::from(u8::MAX) {
        return Err(UrError::Malformed);
    }
    Ok((value, tail))
}

fn decode_u32_arg(rest: &[u8]) -> Result<(u32, &[u8]), UrError> {
    let Some((head, tail)) = rest.split_at_checked(4) else {
        return Err(UrError::Malformed);
    };
    let value = u32::from_be_bytes([head[0], head[1], head[2], head[3]]);
    if value <= u32::from(u16::MAX) {
        return Err(UrError::Malformed);
    }
    Ok((value, tail))
}

fn decode_canonical_bytes(input: &[u8]) -> Result<(&[u8], &[u8]), UrError> {
    let (len, rest) = decode_canonical_head(input, MAJOR_BYTES)?;
    let len = usize::try_from(len).map_err(|_| UrError::Malformed)?;
    let Some((bytes, tail)) = rest.split_at_checked(len) else {
        return Err(UrError::Malformed);
    };
    Ok((bytes, tail))
}

/// Decodes one canonical CBOR byte string of 1 to [`MAX_PAYLOAD_LEN`] bytes with no tail.
pub(super) fn decode_message_bytes(cbor: &[u8]) -> Result<Vec<u8>, UrError> {
    let (bytes, tail) = decode_canonical_bytes(cbor)?;
    if !tail.is_empty() || bytes.is_empty() || bytes.len() > MAX_PAYLOAD_LEN {
        return Err(UrError::Malformed);
    }
    Ok(bytes.to_vec())
}

/// Encodes a multipart UR header and fragment as a canonical 5-element CBOR array.
pub(super) fn encode_part(part: &RawPart) -> Vec<u8> {
    let mut out = Vec::with_capacity(part.data.len().saturating_add(MAX_PART_HEADER_LEN));
    out.push(ARRAY_LEN_5);
    encode_head(&mut out, MAJOR_UINT, u64::from(part.seq_num));
    encode_head(&mut out, MAJOR_UINT, u64::from(part.seq_len));
    encode_head(&mut out, MAJOR_UINT, u64::from(part.message_len));
    encode_head(&mut out, MAJOR_UINT, u64::from(part.checksum));
    encode_head(&mut out, MAJOR_BYTES, part.data.len() as u64);
    out.extend_from_slice(&part.data);
    out
}

/// Decodes a canonical 5-element multipart CBOR array with non-empty data and no tail.
pub(super) fn decode_part(cbor: &[u8]) -> Result<RawPart, UrError> {
    let (&head, rest) = cbor.split_first().ok_or(UrError::Malformed)?;
    if head != ARRAY_LEN_5 {
        return Err(UrError::Malformed);
    }
    let (seq_num, rest) = decode_canonical_head(rest, MAJOR_UINT)?;
    let (seq_len, rest) = decode_canonical_head(rest, MAJOR_UINT)?;
    let (message_len, rest) = decode_canonical_head(rest, MAJOR_UINT)?;
    let (checksum, rest) = decode_canonical_head(rest, MAJOR_UINT)?;
    let (data, tail) = decode_canonical_bytes(rest)?;
    if !tail.is_empty() || data.is_empty() {
        return Err(UrError::Malformed);
    }
    Ok(RawPart {
        seq_num,
        seq_len,
        message_len,
        checksum,
        data: data.to_vec(),
    })
}
