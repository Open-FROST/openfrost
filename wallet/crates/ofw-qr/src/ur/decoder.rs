//! Public `UrDecoder` validating UR parts in strict order and peeling multipart streams.

use std::fmt;

use super::bytewords::decode_minimal;
use super::cbor::decode_message_bytes;
use super::crc32::crc32;
use super::fountain_decoder::{FountainDecoder, FountainOutcome, MessageMeta};
use super::fountain_encoder::{join_fragments, FountainPart};
use super::parse::{
    check_ascii_ur_scheme, parse_multipart_body, parse_ur_type, split_path, ActiveType, PathBody,
};
use super::{Received, UrError, UrMessage, MAX_PART_LEN, SWITCH_AFTER_PARTS};

#[derive(Clone, Copy, PartialEq, Eq)]
struct MessageIdentity {
    ur_type: ActiveType,
    meta: MessageMeta,
}

#[derive(Clone, Copy)]
struct PendingSwitch {
    identity: MessageIdentity,
    seen: usize,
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

fn receive_single(active_type: ActiveType, body: &[u8]) -> Result<Received, UrError> {
    let message = decode_minimal(body)?;
    let payload = decode_message_bytes(&message)?;
    Ok(Received::Complete(UrMessage {
        ur_type: active_type.into_public_or_default(),
        payload,
    }))
}

fn validate_single_fragment(part: &FountainPart, meta: MessageMeta) -> Result<Vec<u8>, UrError> {
    let message = join_fragments(&[part.data.as_slice()], meta.message_len)?;
    if crc32(&message) != meta.checksum {
        return Err(UrError::BadChecksum);
    }
    decode_message_bytes(&message)
}

impl UrDecoder {
    /// Creates an empty decoder with no active message.
    pub fn new() -> Self {
        Self::default()
    }

    /// Clears any multipart message in progress and any pending switch count.
    pub fn reset(&mut self) {
        self.active = None;
        self.pending_switch = None;
    }

    /// Feeds one scanned UR part into the decoder.
    ///
    /// Validation checks length, ASCII scheme, path count, UR type, Bytewords checksum and CBOR
    /// structure in strict order. Invalid parts leave the decoder state unchanged. A valid
    /// multipart part from another message returns [`UrError::OtherMessage`] and keeps the active
    /// scan until [`SWITCH_AFTER_PARTS`] consecutive parts of that same other message arrive with
    /// no active part between those parts. A valid single-part UR completes on its own and leaves any
    /// active multipart scan untouched.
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

    #[cfg(test)]
    pub(super) fn mixed_store_len(&self) -> usize {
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
        if part.len() > MAX_PART_LEN {
            return Err(UrError::TooLong);
        }
        check_ascii_ur_scheme(part)?;

        let mut lower = [0u8; MAX_PART_LEN];
        for (dst, &src) in lower.iter_mut().zip(part.iter()) {
            *dst = src.to_ascii_lowercase();
        }
        let path = split_path(&lower[3..part.len()])?;
        let active_type = parse_ur_type(path.ur_type, allow_bytes)?;

        match path.body {
            PathBody::Single(body) => receive_single(active_type, body),
            PathBody::Multi(seq, body) => self.receive_multi(active_type, seq, body),
        }
    }

    fn receive_multi(
        &mut self,
        active_type: ActiveType,
        seq_bytes: &[u8],
        body: &[u8],
    ) -> Result<Received, UrError> {
        let (part, meta) = parse_multipart_body(seq_bytes, body)?;
        // Validate 1-1 multiparts before touching active or switch state so a malformed part fails
        // without disturbing an active scan.
        let single_payload = if meta.seq_len == 1 {
            Some(validate_single_fragment(&part, meta)?)
        } else {
            None
        };
        let identity = MessageIdentity {
            ur_type: active_type,
            meta,
        };
        if !self.accept_or_switch(identity) {
            return Err(UrError::OtherMessage);
        }
        if let Some(payload) = single_payload {
            self.reset();
            return Ok(Received::Complete(UrMessage {
                ur_type: active_type.into_public_or_default(),
                payload,
            }));
        }
        self.ingest_active(active_type, identity, &part)
    }

    fn accept_or_switch(&mut self, identity: MessageIdentity) -> bool {
        let Some(active) = &self.active else {
            self.pending_switch = None;
            return true;
        };
        if active.identity == identity {
            self.pending_switch = None;
            return true;
        }
        let seen = match self.pending_switch {
            Some(prev) if prev.identity == identity => prev.seen.saturating_add(1),
            _ => 1,
        };
        if seen < SWITCH_AFTER_PARTS {
            self.pending_switch = Some(PendingSwitch { identity, seen });
            return false;
        }
        self.reset();
        true
    }

    fn ingest_active(
        &mut self,
        active_type: ActiveType,
        identity: MessageIdentity,
        part: &FountainPart,
    ) -> Result<Received, UrError> {
        let active = self.active.get_or_insert_with(|| ActiveMessage {
            identity,
            fountain: FountainDecoder::new(identity.meta),
        });
        match active.fountain.receive_part(part) {
            Ok(FountainOutcome::Partial(progress)) => Ok(Received::Partial(progress)),
            Ok(FountainOutcome::Complete(message)) => {
                self.reset();
                let payload = decode_message_bytes(&message)?;
                Ok(Received::Complete(UrMessage {
                    ur_type: active_type.into_public_or_default(),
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
