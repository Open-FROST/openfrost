//! Public `UrDecoder` validating UR parts in strict order and peeling multipart streams.

use std::fmt;

use super::cbor::decode_message_bytes;
use super::fountain_decoder::{FountainDecoder, FountainOutcome};
use super::part::MessageIdentity;
use super::{Received, UrError, UrFragment, UrMessage, UrPart, SWITCH_AFTER_PARTS};

#[derive(Clone, Copy)]
struct PendingSwitch {
    identity: MessageIdentity,
    seen_seq_nums: [u32; SWITCH_AFTER_PARTS],
    seen: usize,
}

impl PendingSwitch {
    fn new(identity: MessageIdentity, seq_num: u32) -> Self {
        let mut seen_seq_nums = [0u32; SWITCH_AFTER_PARTS];
        if let Some(first) = seen_seq_nums.first_mut() {
            *first = seq_num;
        }
        Self {
            identity,
            seen_seq_nums,
            seen: 1,
        }
    }

    /// Records `seq_num` if distinct and returns whether the switch threshold was reached.
    fn record(&mut self, seq_num: u32) -> bool {
        if self
            .seen_seq_nums
            .iter()
            .take(self.seen)
            .any(|&seen| seen == seq_num)
        {
            return false;
        }
        if let Some(slot) = self.seen_seq_nums.get_mut(self.seen) {
            *slot = seq_num;
            self.seen += 1;
        }
        self.seen >= SWITCH_AFTER_PARTS
    }
}

struct ActiveMessage {
    identity: MessageIdentity,
    fountain: FountainDecoder,
}

/// A `UrDecoder` validates scanned UR parts and reassembles single-part or multipart messages.
#[derive(Default)]
pub struct UrDecoder {
    active: Option<ActiveMessage>,
    pending_switch: Option<PendingSwitch>,
}

impl fmt::Debug for UrDecoder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (ur_type, known, total) = match &self.active {
            Some(active) => {
                let p = active.fountain.progress();
                (
                    active.identity.ur_type.public_type(),
                    p.fragments_known,
                    p.fragments_total,
                )
            }
            None => (None, 0, 0),
        };
        f.debug_struct("UrDecoder")
            .field("ur_type", &ur_type)
            .field("fragments_known", &known)
            .field("fragments_total", &total)
            .finish()
    }
}

impl UrDecoder {
    /// Creates an empty decoder with no active message.
    pub fn new() -> Self {
        Self::default()
    }

    /// True while a multipart message is unfinished, even if no fragments are solved.
    /// A standalone completion leaves this state intact. A failed reassembly clears it.
    pub fn has_active(&self) -> bool {
        self.active.is_some()
    }

    /// Clears any multipart message in progress and any pending switch count.
    pub fn reset(&mut self) {
        self.active = None;
        self.pending_switch = None;
    }

    /// Feeds one scanned UR part into the decoder.
    ///
    /// Validation checks length, ASCII scheme, path count, UR type, Bytewords checksum and CBOR
    /// structure in strict order. Invalid parts leave decoder state unchanged. A valid multipart
    /// part from another message returns [`UrError::OtherMessage`] and keeps the active scan. The
    /// decoder tracks distinct sequence numbers of one other message. Once [`SWITCH_AFTER_PARTS`]
    /// distinct parts arrive without an active part, the decoder switches messages. The parts that
    /// count toward a switch are dropped before the eighth part starts the new message. The new
    /// message then completes from the parts that follow, which a looping animation repeats. A
    /// valid single-part UR, or a valid multipart part whose `seqLen` is 1 such as `1-1`, completes
    /// immediately and leaves any active scan untouched.
    pub fn receive(&mut self, part: &[u8]) -> Result<Received, UrError> {
        self.receive_inner(part, false)
    }

    #[cfg(test)]
    pub(super) fn receive_bytes_ur(&mut self, part: &[u8]) -> Result<Option<Vec<u8>>, UrError> {
        match self.receive_inner(part, true)? {
            Received::Partial(_) => Ok(None),
            Received::Complete(msg) => Ok(Some(msg.payload)),
        }
    }

    /// Current number of retained mixed equations, bounded by four times the fragment count.
    /// A new equation can advance a scan before any more fragments are solved.
    pub fn mixed_store_len(&self) -> usize {
        self.active
            .as_ref()
            .map_or(0, |active| active.fountain.mixed_len())
    }

    #[cfg(test)]
    pub(super) fn choose_calls(&self) -> usize {
        self.active
            .as_ref()
            .map_or(0, |active| active.fountain.choose_calls())
    }

    fn receive_inner(&mut self, part: &[u8], allow_bytes: bool) -> Result<Received, UrError> {
        match UrPart::parse_inner(part, allow_bytes)? {
            UrPart::Complete(done) => Ok(Received::Complete(done)),
            UrPart::Fragment(fragment) => {
                if !self.accept_or_switch(fragment.identity, fragment.part.seq_num) {
                    return Err(UrError::OtherMessage);
                }
                self.ingest_active(fragment)
            }
        }
    }

    /// Feeds a parsed fragment to a decoder dedicated to one stream.
    ///
    /// A different stream or fragment width returns [`UrError::OtherMessage`] without
    /// counting toward a switch. A matching part clears any pending switch. As with
    /// [`Self::receive`], completion or failed reassembly resets this decoder.
    pub fn receive_fragment(&mut self, fragment: UrFragment) -> Result<Received, UrError> {
        if let Some(active) = &self.active {
            if active.identity != fragment.identity {
                return Err(UrError::OtherMessage);
            }
        }
        self.pending_switch = None;
        self.ingest_active(fragment)
    }

    fn accept_or_switch(&mut self, identity: MessageIdentity, seq_num: u32) -> bool {
        let Some(active) = &self.active else {
            self.pending_switch = None;
            return true;
        };
        if active.identity == identity {
            self.pending_switch = None;
            return true;
        }
        match &mut self.pending_switch {
            Some(prev) if prev.identity == identity => {
                if prev.record(seq_num) {
                    self.reset();
                    return true;
                }
                return false;
            }
            _ => {}
        }
        let pending = PendingSwitch::new(identity, seq_num);
        if pending.seen >= SWITCH_AFTER_PARTS {
            self.reset();
            return true;
        }
        self.pending_switch = Some(pending);
        false
    }

    fn ingest_active(&mut self, fragment: UrFragment) -> Result<Received, UrError> {
        let UrFragment { identity, part } = fragment;
        let active = self.active.get_or_insert_with(|| ActiveMessage {
            identity,
            fountain: FountainDecoder::new(identity.meta),
        });
        match active.fountain.receive_part(&part) {
            Ok(FountainOutcome::Partial(progress)) => Ok(Received::Partial(progress)),
            Ok(FountainOutcome::Complete(message)) => {
                self.reset();
                let payload = decode_message_bytes(&message)?;
                Ok(Received::Complete(UrMessage {
                    ur_type: identity.ur_type.into_public_or_default(),
                    payload,
                }))
            }
            Err(err) => {
                self.reset();
                Err(err)
            }
        }
    }
}
