//! This module handles frames on the byte stream. It finds the app's magic bytes, decodes the
//! app's frames, and writes the signer's frames.

use crate::transport::Transport;
use frostsnap_comms::{
    make_progress_on_magic_bytes, DeviceSendBody, DeviceSendMessage, Downstream, ReceiveSerial,
    Upstream, BINCODE_CONFIG,
};
use frostsnap_core::bincode::{self, error::DecodeError};
use frostsnap_core::DeviceId;
use std::io;
use std::time::{Duration, Instant};

/// This is how long a half-received frame may wait for its next byte before the stream counts as
/// out of frame. Frostsnap firmware's byte reader also gives up after a second without a byte.
const BYTE_TIMEOUT: Duration = Duration::from_secs(1);

pub(super) enum Next {
    Frame(ReceiveSerial<Upstream>),
    Incomplete,
    /// The bytes don't decode, because the stream lost its framing.
    OutOfFrame,
}

/// `Input` holds bytes from the app not yet consumed.
#[derive(Default)]
pub(super) struct Input {
    bytes: Vec<u8>,
    /// This is when the frame at the front, while it is incomplete, last got a byte.
    partial_since: Option<Instant>,
}

impl Input {
    pub(super) fn push(&mut self, bytes: &[u8]) {
        if !bytes.is_empty() {
            self.partial_since = None;
        }
        self.bytes.extend_from_slice(bytes);
    }

    /// `scan_for_magic_bytes` consumes bytes up to and including the app's magic bytes. It returns
    /// the scan's progress through them, and whether they were found.
    pub(super) fn scan_for_magic_bytes(&mut self, progress: usize) -> (usize, bool) {
        let mut consumed = 0;
        let bytes = self.bytes.iter().copied().inspect(|_| consumed += 1);
        let (progress, found) = make_progress_on_magic_bytes::<Upstream>(bytes, progress);
        self.bytes.drain(..consumed);
        self.partial_since = None;
        (progress, found.is_some())
    }

    pub(super) fn next_frame(&mut self) -> Next {
        match bincode::decode_from_slice(&self.bytes, BINCODE_CONFIG) {
            Ok((frame, len)) => {
                self.bytes.drain(..len);
                self.partial_since = None;
                Next::Frame(frame)
            }
            Err(DecodeError::UnexpectedEnd { .. }) if self.bytes.is_empty() => Next::Incomplete,
            Err(DecodeError::UnexpectedEnd { .. }) => {
                let since = *self.partial_since.get_or_insert_with(Instant::now);
                match since.elapsed() > BYTE_TIMEOUT {
                    true => Next::OutOfFrame,
                    false => Next::Incomplete,
                }
            }
            Err(_) => Next::OutOfFrame,
        }
    }
}

/// `send` sends `body` from `id`. Every body goes as `EncapsV0`, as the protocol requires.
pub(super) fn send(
    transport: &mut impl Transport,
    id: DeviceId,
    body: DeviceSendBody,
) -> io::Result<()> {
    let message = DeviceSendMessage { from: id, body };
    write_frame(transport, ReceiveSerial::Message(message.into()))
}

/// `write_frame` writes one whole frame in a single `write_all` call. If the link delivers only
/// part of the frame, the transport returns `TimedOut` (see [`Transport`]), and the session goes
/// back to waiting for the app's magic bytes.
pub(super) fn write_frame(
    transport: &mut impl Transport,
    frame: ReceiveSerial<Downstream>,
) -> io::Result<()> {
    let bytes = bincode::encode_to_vec(frame, BINCODE_CONFIG).map_err(io::Error::other)?;
    transport.write_all(&bytes)
}
