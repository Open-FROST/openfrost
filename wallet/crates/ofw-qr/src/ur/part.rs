//! Parse once before choosing a decoder. All construction paths validate the part.

use super::bytewords::decode_minimal;
use super::cbor::decode_message_bytes;
use super::crc32::crc32;
use super::fountain_decoder::MessageMeta;
use super::fountain_encoder::{join_fragments, FountainPart};
use super::parse::{
    check_ascii_ur_scheme, parse_multipart_body, parse_ur_type, split_path, ActiveType, PathBody,
};
use super::{UrError, UrMessage, UrType, MAX_PART_LEN};

/// The UR type, sequence length, message length and checksum of an animation.
/// This identifies a stream for routing only. The checksum cannot authenticate a reply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StreamKey {
    ur_type: UrType,
    seq_len: usize,
    message_len: usize,
    checksum: u32,
}

// Peeling also requires the same fragment width throughout the stream.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct MessageIdentity {
    pub(super) ur_type: ActiveType,
    pub(super) meta: MessageMeta,
}

/// A validated part of an animation with more than one fragment.
/// Pass this to [`super::UrDecoder::receive_fragment`] after choosing a decoder.
pub struct UrFragment {
    pub(super) identity: MessageIdentity,
    pub(super) part: FountainPart,
}

impl UrFragment {
    /// Identifies the animation independently of sequence number and letter case.
    pub fn key(&self) -> StreamKey {
        let meta = self.identity.meta;
        StreamKey {
            ur_type: self.identity.ur_type.into_public_or_default(),
            seq_len: meta.seq_len,
            message_len: meta.message_len,
            checksum: meta.checksum,
        }
    }
}

/// A validated UR ready for delivery or routing to a stream's decoder.
pub enum UrPart {
    /// A single-part UR or a complete one-fragment fountain message.
    Complete(UrMessage),
    /// One part of an animation. The full message checksum is checked on completion.
    Fragment(UrFragment),
}

impl UrPart {
    /// Applies the same part checks as [`super::UrDecoder::receive`] without changing any scan.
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
                    let identity = MessageIdentity { ur_type, meta };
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
