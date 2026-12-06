//! Public `UrDecoder` validating UR parts in strict order and peeling multipart streams.

use std::fmt;

use super::bytewords::decode_minimal;
use super::cbor::decode_message_bytes;
use super::fountain_decoder::{FountainDecoder, FountainOutcome, MessageMeta};
use super::parse::{
    check_ascii_ur_scheme, parse_multipart_body, parse_ur_type, split_path, ActiveType, PathBody,
};
use super::{Received, UrError, UrMessage, MAX_PART_LEN};

struct ActiveMessage {
    ur_type: ActiveType,
    fountain: FountainDecoder,
}

/// A `UrDecoder` validates scanned UR parts and reassembles single-part or multipart messages.
#[derive(Default)]
pub struct UrDecoder {
    active: Option<ActiveMessage>,
}

impl fmt::Debug for UrDecoder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (ur_type, known, total) = match &self.active {
            Some(active) => {
                let p = active.fountain.progress();
                (
                    active.ur_type.public_type(),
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

    /// Clears any multipart message in progress.
    pub fn reset(&mut self) {
        self.active = None;
    }

    /// Feeds one scanned UR part into the decoder.
    ///
    /// Validation checks length, ASCII scheme, path count, UR type, Bytewords checksum and CBOR
    /// structure in strict order. Invalid parts leave the decoder state unchanged. A valid part
    /// from another message drops the active message and starts the new message.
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
            PathBody::Single(body) => self.receive_single(active_type, body),
            PathBody::Multi(seq, body) => self.receive_multi(active_type, seq, body),
        }
    }

    fn receive_single(
        &mut self,
        active_type: ActiveType,
        body: &[u8],
    ) -> Result<Received, UrError> {
        let message = decode_minimal(body)?;
        let payload = decode_message_bytes(&message)?;
        self.reset();
        Ok(Received::Complete(UrMessage {
            ur_type: active_type.into_public_or_default(),
            payload,
        }))
    }

    fn receive_multi(
        &mut self,
        active_type: ActiveType,
        seq_bytes: &[u8],
        body: &[u8],
    ) -> Result<Received, UrError> {
        let (part, meta) = parse_multipart_body(seq_bytes, body)?;
        let outcome = self.active_fountain(active_type, meta).receive_part(&part);
        match outcome {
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

    fn active_fountain(
        &mut self,
        active_type: ActiveType,
        meta: MessageMeta,
    ) -> &mut FountainDecoder {
        // Switch cleanly when a valid part belongs to a different message.
        let needs_switch = self
            .active
            .as_ref()
            .is_none_or(|a| a.ur_type != active_type || a.fountain.meta() != meta);
        if needs_switch {
            self.active = Some(ActiveMessage {
                ur_type: active_type,
                fountain: FountainDecoder::new(meta),
            });
        }
        let active = self.active.get_or_insert_with(|| ActiveMessage {
            ur_type: active_type,
            fountain: FountainDecoder::new(meta),
        });
        &mut active.fountain
    }
}
