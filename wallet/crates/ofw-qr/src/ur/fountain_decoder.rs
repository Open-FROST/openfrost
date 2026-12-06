//! Fountain decoder matching Blockchain Commons' bc-ur peeling algorithm with a bounded store.

use std::collections::{BTreeMap, VecDeque};

use super::bitset::FragmentSet;
use super::chooser::{choose_fragments_with_sampler, xor_into};
use super::crc32::crc32;
use super::fountain_encoder::{join_fragments, FountainPart};
use super::sampler::RandomSampler;
use super::{Progress, UrError};

/// Multiplier capping stored mixed parts at `4 * seq_len`, bounding memory near four message sizes.
const MAX_MIXED_FACTOR: usize = 4;

/// Identity fields shared by all valid fountain parts of one multipart message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct MessageMeta {
    pub(super) seq_len: usize,
    pub(super) message_len: usize,
    pub(super) checksum: u32,
    pub(super) fragment_len: usize,
}

/// Result of feeding one validated fountain part into [`FountainDecoder`].
pub(super) enum FountainOutcome {
    Partial(Progress),
    Complete(Vec<u8>),
}

/// Peels simple and mixed fountain parts until every fragment is solved.
pub(super) struct FountainDecoder {
    meta: MessageMeta,
    last_seq_num: Option<u32>,
    sampler: RandomSampler,
    received: FragmentSet,
    simple_parts: BTreeMap<usize, Vec<u8>>,
    mixed_parts: BTreeMap<FragmentSet, Vec<u8>>,
    queue: VecDeque<(FragmentSet, Vec<u8>)>,
    #[cfg(test)]
    choose_calls: usize,
}

impl FountainDecoder {
    pub(super) fn new(meta: MessageMeta) -> Self {
        Self {
            meta,
            last_seq_num: None,
            sampler: RandomSampler::for_degree(meta.seq_len),
            received: FragmentSet::empty(),
            simple_parts: BTreeMap::new(),
            mixed_parts: BTreeMap::new(),
            queue: VecDeque::new(),
            #[cfg(test)]
            choose_calls: 0,
        }
    }

    pub(super) fn meta(&self) -> MessageMeta {
        self.meta
    }

    pub(super) fn progress(&self) -> Progress {
        Progress {
            fragments_known: self.simple_parts.len(),
            fragments_total: self.meta.seq_len,
        }
    }

    /// Processes one validated part and returns progress or the verified CBOR message bytes.
    pub(super) fn receive_part(&mut self, part: &FountainPart) -> Result<FountainOutcome, UrError> {
        // Cameras capture repeated frames of the same QR code, so skip consecutive duplicates.
        if self.last_seq_num == Some(part.seq_num) {
            return Ok(FountainOutcome::Partial(self.progress()));
        }
        self.last_seq_num = Some(part.seq_num);

        #[cfg(test)]
        {
            self.choose_calls += 1;
        }
        let indexes = choose_fragments_with_sampler(
            part.seq_num,
            self.meta.seq_len,
            self.meta.checksum,
            &self.sampler,
        );
        self.queue.push_back((indexes, part.data.clone()));
        self.drain_queue();

        if self.simple_parts.len() == self.meta.seq_len {
            self.reassemble()
        } else {
            Ok(FountainOutcome::Partial(self.progress()))
        }
    }

    fn drain_queue(&mut self) {
        while self.simple_parts.len() < self.meta.seq_len {
            let Some((indexes, data)) = self.queue.pop_front() else {
                break;
            };
            if indexes.is_simple() {
                self.process_simple(indexes, data);
            } else {
                self.process_mixed(indexes, data);
            }
        }
    }

    fn process_simple(&mut self, indexes: FragmentSet, data: Vec<u8>) {
        let Some(index) = indexes.single_index() else {
            return;
        };
        if self.received.contains(index) {
            return;
        }
        self.received.insert(index);
        self.simple_parts.insert(index, data.clone());
        if self.simple_parts.len() < self.meta.seq_len {
            self.reduce_mixed_by(indexes, &data);
        }
    }

    fn process_mixed(&mut self, mut indexes: FragmentSet, mut data: Vec<u8>) {
        if self.mixed_parts.contains_key(&indexes) {
            return;
        }
        self.reduce_by_known(&mut indexes, &mut data);
        if indexes.is_simple() {
            self.queue.push_back((indexes, data));
            return;
        }
        self.reduce_mixed_by(indexes, &data);
        let max_mixed = self.meta.seq_len.saturating_mul(MAX_MIXED_FACTOR);
        // Drop the new mixed part once the store reaches `4 * seq_len` so memory stays bounded.
        if !self.mixed_parts.contains_key(&indexes) && self.mixed_parts.len() < max_mixed {
            self.mixed_parts.insert(indexes, data);
        }
    }

    fn reduce_by_known(&self, indexes: &mut FragmentSet, data: &mut [u8]) {
        let overlap = indexes.intersection(&self.received);
        for known_idx in overlap.iter() {
            if indexes.is_simple() {
                break;
            }
            if let Some(known_data) = self.simple_parts.get(&known_idx) {
                *indexes = indexes.difference(&FragmentSet::single(known_idx));
                xor_into(data, known_data);
            }
        }
        for (mixed_idx, mixed_data) in &self.mixed_parts {
            if mixed_idx.is_strict_subset(indexes) {
                *indexes = indexes.difference(mixed_idx);
                xor_into(data, mixed_data);
            }
        }
    }

    fn reduce_mixed_by(&mut self, reducer_idx: FragmentSet, reducer_data: &[u8]) {
        let old = std::mem::take(&mut self.mixed_parts);
        let mut next = BTreeMap::new();
        for (mut idx, mut data) in old {
            if reducer_idx.is_strict_subset(&idx) {
                idx = idx.difference(&reducer_idx);
                xor_into(&mut data, reducer_data);
            }
            if idx.is_simple() {
                self.queue.push_back((idx, data));
            } else {
                next.entry(idx).or_insert(data);
            }
        }
        self.mixed_parts = next;
    }

    fn reassemble(&self) -> Result<FountainOutcome, UrError> {
        let ordered: Vec<&[u8]> = self.simple_parts.values().map(Vec::as_slice).collect();
        let message = join_fragments(&ordered, self.meta.message_len)?;
        if crc32(&message) != self.meta.checksum {
            return Err(UrError::BadChecksum);
        }
        Ok(FountainOutcome::Complete(message))
    }

    #[cfg(test)]
    pub(super) fn mixed_len(&self) -> usize {
        self.mixed_parts.len()
    }

    #[cfg(test)]
    pub(super) fn choose_calls(&self) -> usize {
        self.choose_calls
    }
}
