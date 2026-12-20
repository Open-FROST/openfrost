//! Parse once before choosing a decoder.

use super::bytewords::decode_minimal;
use super::cbor::decode_message_bytes;
use super::crc32::crc32;
use super::fountain_decoder::MessageMeta;
use super::fountain_encoder::{join_fragments, FountainPart};
use super::parse::{
    check_ascii_ur_scheme, parse_multipart_body, parse_ur_type, split_path, ActiveType, PathBody,
};
use super::{UrError, UrMessage, MAX_PART_LEN};

/// The UR type, sequence length, message length, checksum and fragment length
/// shared by an animation. The checksum cannot authenticate a reply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StreamKey {
    pub(super) ur_type: ActiveType,
    pub(super) meta: MessageMeta,
}

/// A validated part of an animation with more than one fragment.
/// Pass this to [`super::UrDecoder::receive_fragment`] after choosing a decoder.
pub struct UrFragment {
    pub(super) identity: StreamKey,
    pub(super) part: FountainPart,
}

impl UrFragment {
    /// Identifies the animation independently of sequence number and letter case.
    pub fn key(&self) -> StreamKey {
        self.identity
    }
}

/// A complete message or an animation fragment for a decoder.
pub enum UrPart {
    /// A complete message. Callers can wrap any [`UrMessage`] here, including a reassembled one.
    Complete(UrMessage),
    /// One part of an animation. The full message checksum is checked on completion.
    Fragment(UrFragment),
}

impl UrPart {
    /// Applies the same part checks as [`super::UrDecoder::receive`] without changing any scan.
    /// Returns [`Self::Complete`] only for a valid single-part UR or one-fragment fountain
    /// message. Other valid parts yield [`Self::Fragment`].
    pub fn parse(part: &[u8]) -> Result<Self, UrError> {
        Self::parse_inner(part, false)
    }

    pub(super) fn parse_inner(part: &[u8], allow_bytes: bool) -> Result<Self, UrError> {
        if part.len() > MAX_PART_LEN {
            return Err(UrError::TooLong);
        }
        check_ascii_ur_scheme(part)?;
        let mut lower = [0u8; MAX_PART_LEN];
        for (dst, &src) in lower.iter_mut().zip(part.iter()) {
            *dst = src.to_ascii_lowercase();
        }
        let path = split_path(&lower[3..part.len()])?;
        let ur_type = parse_ur_type(path.ur_type, allow_bytes)?;
        let message = match path.body {
            PathBody::Single(body) => decode_minimal(body)?,
            PathBody::Multi(seq, body) => {
                let (part, meta) = parse_multipart_body(seq, body)?;
                if meta.seq_len > 1 {
                    let identity = StreamKey { ur_type, meta };
                    return Ok(Self::Fragment(UrFragment { identity, part }));
                }
                single_fragment(&part, meta)?
            }
        };
        Ok(Self::Complete(UrMessage {
            ur_type: ur_type.into_public_or_default(),
            payload: decode_message_bytes(&message)?,
        }))
    }
}

fn single_fragment(part: &FountainPart, meta: MessageMeta) -> Result<Vec<u8>, UrError> {
    let message = join_fragments(&[part.data.as_slice()], meta.message_len)?;
    if crc32(&message) != meta.checksum {
        return Err(UrError::BadChecksum);
    }
    Ok(message)
}
