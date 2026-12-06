//! Fountain encoder matching Blockchain Commons' bc-ur `FountainEncoder`.

use std::fmt;

use super::bitset::FragmentSet;
use super::cbor::{encode_part, RawPart};
use super::chooser::{choose_fragments_with_sampler, xor_into};
use super::crc32::crc32;
use super::sampler::RandomSampler;
use super::UrError;

#[cfg(test)]
use super::cbor::decode_part;
#[cfg(test)]
use super::tests_chooser::hex_encode;
#[cfg(test)]
use super::MIN_FRAGMENT_LEN;

/// One multipart UR fragment with its fountain header metadata.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct FountainPart {
    pub(super) seq_num: u32,
    pub(super) seq_len: usize,
    pub(super) message_len: usize,
    pub(super) checksum: u32,
    pub(super) data: Vec<u8>,
}

impl fmt::Debug for FountainPart {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FountainPart")
            .field("seq_num", &self.seq_num)
            .field("seq_len", &self.seq_len)
            .field("message_len", &self.message_len)
            .field("checksum", &self.checksum)
            .field("data_len", &self.data.len())
            .finish()
    }
}

impl FountainPart {
    pub(super) fn from_meta(
        seq_num: u32,
        meta: super::fountain_decoder::MessageMeta,
        data: Vec<u8>,
    ) -> Self {
        Self {
            seq_num,
            seq_len: meta.seq_len,
            message_len: meta.message_len,
            checksum: meta.checksum,
            data,
        }
    }

    /// Serializes this part as a canonical 5-element CBOR array.
    pub(super) fn to_cbor(&self) -> Vec<u8> {
        encode_part(&RawPart {
            seq_num: self.seq_num,
            seq_len: self.seq_len as u32,
            message_len: self.message_len as u32,
            checksum: self.checksum,
            data: self.data.clone(),
        })
    }

    #[cfg(test)]
    pub(super) fn from_cbor(cbor: &[u8]) -> Result<Self, UrError> {
        let raw = decode_part(cbor)?;
        Ok(Self {
            seq_num: raw.seq_num,
            seq_len: raw.seq_len as usize,
            message_len: raw.message_len as usize,
            checksum: raw.checksum,
            data: raw.data,
        })
    }

    #[cfg(test)]
    pub(super) fn description(&self) -> String {
        format!(
            "seqNum:{}, seqLen:{}, messageLen:{}, checksum:{}, data:{}",
            self.seq_num,
            self.seq_len,
            self.message_len,
            self.checksum,
            hex_encode(&self.data),
        )
    }
}

/// Finds the reference `bc-ur` nominal fragment length for `message_len`.
///
/// When `max_fragment_len` sits near `min_fragment_len`, integer ceiling division across the
/// bounded fragment count can round the chosen fragment length above `max_fragment_len`. Callers
/// that get a single fragment use the static single-part UR form instead of fountain parts.
pub(super) fn find_nominal_fragment_length(
    message_len: usize,
    min_fragment_len: usize,
    max_fragment_len: usize,
) -> usize {
    let max_fragment_count = message_len / min_fragment_len;
    if max_fragment_count == 0 {
        return message_len;
    }
    let mut fragment_len = message_len;
    for fragment_count in 1..=max_fragment_count {
        fragment_len = message_len.div_ceil(fragment_count);
        if fragment_len <= max_fragment_len {
            break;
        }
    }
    fragment_len
}

/// Splits `message` into equal-length fragments, zero-padding the final fragment.
pub(super) fn partition_message(message: &[u8], fragment_len: usize) -> Vec<Vec<u8>> {
    if fragment_len == 0 {
        return Vec::new();
    }
    message
        .chunks(fragment_len)
        .map(|chunk| {
            let mut fragment = Vec::with_capacity(fragment_len);
            fragment.extend_from_slice(chunk);
            fragment.resize(fragment_len, 0);
            fragment
        })
        .collect()
}

/// Joins ordered fragments, verifies zero padding after `message_len`, and trims the message.
pub(super) fn join_fragments<T: AsRef<[u8]>>(
    fragments: &[T],
    message_len: usize,
) -> Result<Vec<u8>, UrError> {
    let total_len = fragments
        .iter()
        .try_fold(0usize, |acc, frag| acc.checked_add(frag.as_ref().len()))
        .ok_or(UrError::Malformed)?;
    if message_len > total_len {
        return Err(UrError::Malformed);
    }
    let mut joined = Vec::with_capacity(total_len);
    for frag in fragments {
        joined.extend_from_slice(frag.as_ref());
    }
    if joined[message_len..].iter().any(|&b| b != 0) {
        return Err(UrError::Malformed);
    }
    joined.truncate(message_len);
    Ok(joined)
}

/// Generates pure and rateless fountain parts from a CBOR-wrapped UR message.
pub(super) struct FountainEncoder {
    message_len: usize,
    checksum: u32,
    fragment_len: usize,
    fragments: Vec<Vec<u8>>,
    sampler: RandomSampler,
    seq_num: u32,
}

impl FountainEncoder {
    #[cfg(test)]
    pub(super) fn new(message: &[u8], max_fragment_len: usize, first_seq_num: u32) -> Self {
        let fragment_len =
            find_nominal_fragment_length(message.len(), MIN_FRAGMENT_LEN, max_fragment_len);
        Self::with_fragment_len(message, fragment_len, first_seq_num)
    }

    /// Builds a fountain encoder from `message` at an already validated `fragment_len`.
    pub(super) fn with_fragment_len(
        message: &[u8],
        fragment_len: usize,
        first_seq_num: u32,
    ) -> Self {
        let fragments = partition_message(message, fragment_len);
        let sampler = RandomSampler::for_degree(fragments.len());
        Self {
            message_len: message.len(),
            checksum: crc32(message),
            fragment_len,
            fragments,
            sampler,
            seq_num: first_seq_num,
        }
    }

    pub(super) fn seq_len(&self) -> usize {
        self.fragments.len()
    }

    pub(super) fn seq_num(&self) -> u32 {
        self.seq_num
    }

    #[cfg(test)]
    pub(super) fn is_complete(&self) -> bool {
        (self.seq_num as usize) >= self.seq_len()
    }

    /// Resets the sequence counter so the next emitted part starts at sequence number 1.
    pub(super) fn reset_seq_num(&mut self) {
        self.seq_num = 0;
    }

    #[cfg(test)]
    pub(super) fn set_seq_num_for_test(&mut self, seq_num: u32) {
        self.seq_num = seq_num;
    }

    /// Advances `seq_num` and produces the next pure or mixed fountain part.
    pub(super) fn next_part(&mut self) -> FountainPart {
        self.seq_num = self.seq_num.wrapping_add(1);
        let indexes = choose_fragments_with_sampler(
            self.seq_num,
            self.seq_len(),
            self.checksum,
            &self.sampler,
        );
        let data = self.mix(indexes);
        FountainPart {
            seq_num: self.seq_num,
            seq_len: self.seq_len(),
            message_len: self.message_len,
            checksum: self.checksum,
            data,
        }
    }

    fn mix(&self, indexes: FragmentSet) -> Vec<u8> {
        let mut out = vec![0u8; self.fragment_len];
        for index in indexes.iter() {
            if let Some(frag) = self.fragments.get(index) {
                xor_into(&mut out, frag);
            }
        }
        out
    }
}
