//! Strict parsing of UR framing, types, sequence components and multipart CBOR bodies.

use super::bytewords::decode_minimal;
use super::cbor::{decode_part, MAX_MESSAGE_LEN};
use super::fountain_decoder::MessageMeta;
use super::fountain_encoder::FountainPart;
use super::{UrError, UrType, MAX_FRAGMENTS};

/// Internal UR type tag that keeps the bc-ur `bytes` test type out of the public API.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ActiveType {
    Public(UrType),
    #[cfg(test)]
    Bytes,
}

impl ActiveType {
    pub(super) fn public_type(self) -> Option<UrType> {
        match self {
            Self::Public(ty) => Some(ty),
            #[cfg(test)]
            Self::Bytes => None,
        }
    }

    pub(super) fn into_public_or_default(self) -> UrType {
        match self {
            Self::Public(ty) => ty,
            #[cfg(test)]
            Self::Bytes => UrType::FrostEnvelope,
        }
    }
}

pub(super) struct SplitPath<'a> {
    pub(super) ur_type: &'a [u8],
    pub(super) body: PathBody<'a>,
}

pub(super) enum PathBody<'a> {
    Single(&'a [u8]),
    Multi(&'a [u8], &'a [u8]),
}

/// Requires all bytes to be ASCII and start with `ur:` in any letter case.
pub(super) fn check_ascii_ur_scheme(part: &[u8]) -> Result<(), UrError> {
    if !part.is_ascii() {
        return Err(UrError::NotUr);
    }
    let Some(prefix) = part.get(..3) else {
        return Err(UrError::NotUr);
    };
    if !prefix.eq_ignore_ascii_case(b"ur:") {
        return Err(UrError::NotUr);
    }
    Ok(())
}

/// Splits the lowercased path after `ur:` into two or three non-empty slash components.
pub(super) fn split_path(path: &[u8]) -> Result<SplitPath<'_>, UrError> {
    let mut parts = path.split(|&b| b == b'/');
    let ur_type = parts
        .next()
        .filter(|s| !s.is_empty())
        .ok_or(UrError::Malformed)?;
    let first = parts
        .next()
        .filter(|s| !s.is_empty())
        .ok_or(UrError::Malformed)?;
    let body = match parts.next() {
        None => PathBody::Single(first),
        Some(second) if !second.is_empty() && parts.next().is_none() => {
            PathBody::Multi(first, second)
        }
        Some(_) => return Err(UrError::Malformed),
    };
    Ok(SplitPath { ur_type, body })
}

/// Validates `[a-z0-9-]+` syntax before matching against the supported UR types.
pub(super) fn parse_ur_type(bytes: &[u8], allow_bytes: bool) -> Result<ActiveType, UrError> {
    let valid_chars = !bytes.is_empty()
        && bytes
            .iter()
            .all(|&b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'-'));
    if !valid_chars {
        return Err(UrError::Malformed);
    }
    match bytes {
        b"frost-envelope" => Ok(ActiveType::Public(UrType::FrostEnvelope)),
        b"crypto-psbt" => Ok(ActiveType::Public(UrType::CryptoPsbt)),
        b"psbt" => Ok(ActiveType::Public(UrType::Psbt)),
        #[cfg(test)]
        b"bytes" if allow_bytes => Ok(ActiveType::Bytes),
        _ => {
            let _ = allow_bytes;
            Err(UrError::UnknownType)
        }
    }
}

/// Parses `<seqNum>-<seqLen>`, Bytewords and CBOR part fields, verifying cross-field consistency.
pub(super) fn parse_multipart_body(
    seq_bytes: &[u8],
    body: &[u8],
) -> Result<(FountainPart, MessageMeta), UrError> {
    let (text_seq_num, text_seq_len) = parse_seq_component(seq_bytes)?;
    let cbor = decode_minimal(body)?;
    let raw = decode_part(&cbor)?;
    validate_part_fields(text_seq_num, text_seq_len, raw)
}

fn validate_part_fields(
    text_seq_num: u32,
    text_seq_len: usize,
    raw: super::cbor::RawPart,
) -> Result<(FountainPart, MessageMeta), UrError> {
    let message_len = usize::try_from(raw.message_len).map_err(|_| UrError::Malformed)?;
    let seq_len_u32 = u32::try_from(text_seq_len).map_err(|_| UrError::Malformed)?;
    if raw.seq_num != text_seq_num
        || raw.seq_len != seq_len_u32
        || message_len == 0
        || message_len > MAX_MESSAGE_LEN
        || text_seq_len != message_len.div_ceil(raw.data.len())
    {
        return Err(UrError::Malformed);
    }
    let meta = MessageMeta {
        seq_len: text_seq_len,
        message_len,
        checksum: raw.checksum,
        fragment_len: raw.data.len(),
    };
    let part = FountainPart::from_meta(raw.seq_num, meta, raw.data);
    Ok((part, meta))
}

fn parse_seq_component(seq: &[u8]) -> Result<(u32, usize), UrError> {
    let mut halves = seq.split(|&b| b == b'-');
    let num_bytes = halves.next().ok_or(UrError::Malformed)?;
    let len_bytes = halves.next().ok_or(UrError::Malformed)?;
    if halves.next().is_some() {
        return Err(UrError::Malformed);
    }
    let seq_num = parse_positive_u32(num_bytes)?;
    let seq_len =
        usize::try_from(parse_positive_u32(len_bytes)?).map_err(|_| UrError::Malformed)?;
    if seq_len > MAX_FRAGMENTS {
        return Err(UrError::Malformed);
    }
    Ok((seq_num, seq_len))
}

fn parse_positive_u32(digits: &[u8]) -> Result<u32, UrError> {
    let (&first, rest) = digits.split_first().ok_or(UrError::Malformed)?;
    if !matches!(first, b'1'..=b'9') {
        return Err(UrError::Malformed);
    }
    let mut value = u32::from(first - b'0');
    for &byte in rest {
        if !byte.is_ascii_digit() {
            return Err(UrError::Malformed);
        }
        value = value
            .checked_mul(10)
            .and_then(|v| v.checked_add(u32::from(byte - b'0')))
            .ok_or(UrError::Malformed)?;
    }
    Ok(value)
}
