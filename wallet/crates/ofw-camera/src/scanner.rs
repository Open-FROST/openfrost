//! Convert one frame at a time into a typed reply.

use crate::{frames::Slot, Frames};
use ofw_qr::scan::{self, Frame};
use ofw_qr::ur::{self, Received, StreamKey, UrDecoder, UrFragment, UrMessage, UrPart};
use ofw_secret::wipe;
use std::sync::{Arc, Mutex, Weak};

const COMPLETE: u8 = 100;
/// Maximum number of unfinished animations a scanner can retain.
pub const MAX_STREAMS: usize = 4;

#[cfg(test)]
mod regressions;
#[cfg(test)]
mod streams;
#[cfg(test)]
mod tests;

/// Current phase of the scanner.
#[derive(Debug, Clone, Copy, Default, Eq, PartialEq)]
pub enum State {
    /// Waiting for a valid part.
    #[default]
    Idle,
    /// One or more animations are in progress.
    Collecting,
    /// A reply was delivered. The next accepted part can start or resume another scan.
    Complete,
}

/// Progress of the leading animation or the most recent completion.
#[derive(Debug, Clone, Copy, Default, Eq, PartialEq)]
pub struct Progress {
    /// Accepted sightings of this stream, including repeated parts.
    pub parts_seen: usize,
    /// Percentage of fragments solved, or 100 at completion.
    pub estimated_percent: u8,
    /// Unfinished animations held in memory, at most [`MAX_STREAMS`].
    pub streams: usize,
}

#[derive(PartialEq, Eq)]
enum Completed {
    Animation(StreamKey),
    Standalone([u8; 32]),
}

struct Stream {
    key: StreamKey,
    decoder: UrDecoder,
    parts_seen: usize,
    fragments: ur::Progress,
}

/// Tracks up to [`MAX_STREAMS`] animations. Each poll returns the first completion
/// in reader order. The other decoders can still finish on later frames.
#[derive(Default)]
pub struct Scanner {
    // Oldest progress first. A repeated sighting cannot postpone eviction.
    streams: Vec<Stream>,
    // Keep only keys, oldest sighting first. These never occupy a decoder slot.
    completed: Vec<Completed>,
    winner_parts: Option<usize>,
    slot: Weak<Mutex<Slot>>,
}

impl Scanner {
    /// Creates an empty scanner with no previous reply.
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the current phase.
    pub fn state(&self) -> State {
        if self.winner_parts.is_some() {
            State::Complete
        } else if self.streams.is_empty() {
            State::Idle
        } else {
            State::Collecting
        }
    }

    /// Reports the winner until another animation accepts a part. Otherwise,
    /// the highest solved fraction leads. Most recent progress breaks ties.
    pub fn progress(&self) -> Progress {
        let streams = self.streams.len();
        if let Some(parts_seen) = self.winner_parts {
            return Progress {
                streams,
                parts_seen,
                estimated_percent: COMPLETE,
            };
        }
        // Compare exact fractions before rounding. Both factors are at most MAX_FRAGMENTS.
        let leader = self.streams.iter().max_by(|a, b| {
            let (a, b) = (a.fragments, b.fragments);
            (a.fragments_known * b.fragments_total).cmp(&(b.fragments_known * a.fragments_total))
        });
        let Some(stream) = leader else {
            return Progress::default();
        };
        let solved = stream.fragments.fragments_known * usize::from(COMPLETE);
        Progress {
            streams,
            parts_seen: stream.parts_seen,
            estimated_percent: (solved / stream.fragments.fragments_total) as u8,
        }
    }

    /// Drops every decoder and all completed keys. Discards a pending frame in
    /// the last slot if available. A fresh frame may deliver the same reply.
    pub fn reset(&mut self) {
        if let Some(slot) = self.slot.upgrade() {
            Frames(slot).read(|_, _, _| ());
        }
        self.streams.clear();
        self.completed.clear();
        self.winner_parts = None;
    }

    /// Consumes at most one frame, skipping invalid codes and remembered replies.
    /// The scanner retains up to [`ofw_qr::scan::MAX_CODES_PER_FRAME`] completed keys.
    /// A new result displaces the least recently seen key when full.
    /// The caller must check the message type, payload and exchange.
    pub fn scan(&mut self, frames: &Frames) -> Option<UrMessage> {
        self.slot = Arc::downgrade(&frames.0);
        let codes = frames.read(|pixels, width, height| {
            let frame = Frame::new(pixels, width, height, width).ok()?;
            Some(Codes(scan::read(&frame)))
        })??;
        self.receive_frame(&codes.0)
    }

    fn receive_frame(&mut self, parts: &[impl AsRef<[u8]>]) -> Option<UrMessage> {
        parts
            .iter()
            .find_map(|part| match UrPart::parse(part.as_ref()).ok()? {
                UrPart::Complete(message) => self.standalone(message),
                UrPart::Fragment(part) => self.fragment(part),
            })
    }

    fn is_repeat(&mut self, key: &Completed) -> bool {
        let Some(index) = self.completed.iter().position(|seen| seen == key) else {
            return false;
        };
        self.completed[index..].rotate_left(1);
        true
    }

    fn finish(&mut self, key: Completed, parts_seen: usize) {
        // One full frame of replies must fit so early codes cannot alternate
        // as winners and keep the last code from reaching its decoder.
        if self.completed.len() == scan::MAX_CODES_PER_FRAME {
            self.completed.remove(0);
        }
        self.completed.push(key);
        self.winner_parts = Some(parts_seen);
    }

    fn standalone(&mut self, mut message: UrMessage) -> Option<UrMessage> {
        let key = Completed::Standalone(message.fingerprint());
        if self.is_repeat(&key) {
            wipe(&mut message.payload);
            return None;
        }
        self.finish(key, 1);
        Some(message)
    }

    fn fragment(&mut self, part: UrFragment) -> Option<UrMessage> {
        let key = part.key();
        if self.is_repeat(&Completed::Animation(key)) {
            return None;
        }
        let Some(index) = self.streams.iter().position(|stream| stream.key == key) else {
            self.start(part);
            return None;
        };
        let stream = &mut self.streams[index];
        let mixed = stream.decoder.mixed_store_len();
        match stream.decoder.receive_fragment(part) {
            Ok(Received::Complete(message)) => {
                let parts_seen = stream.parts_seen.saturating_add(1);
                self.streams.remove(index);
                self.finish(Completed::Animation(key), parts_seen);
                return Some(message);
            }
            Ok(Received::Partial(progress)) => self.record(index, progress, mixed),
            // Failed reassembly clears only the affected decoder.
            Err(_) if !stream.decoder.has_active() => {
                self.streams.remove(index);
                self.winner_parts = None;
            }
            Err(_) => {}
        }
        None
    }

    fn start(&mut self, part: UrFragment) {
        // Evict before allocating the next fountain store. A validated animation
        // needs at least two fragments, so its first part always leaves work.
        if self.streams.len() == MAX_STREAMS {
            self.streams.remove(0);
        }
        let key = part.key();
        let mut decoder = UrDecoder::new();
        if let Ok(Received::Partial(fragments)) = decoder.receive_fragment(part) {
            self.streams.push(Stream {
                key,
                decoder,
                parts_seen: 1,
                fragments,
            });
            self.winner_parts = None;
        }
    }

    fn record(&mut self, index: usize, progress: ur::Progress, previous_mixed: usize) {
        self.winner_parts = None;
        let stream = &mut self.streams[index];
        stream.parts_seen = stream.parts_seen.saturating_add(1);
        // A new mixed equation can help even before any fragment is solved.
        if progress.fragments_known > stream.fragments.fragments_known
            || stream.decoder.mixed_store_len() > previous_mixed
        {
            stream.fragments = progress;
            self.streams[index..].rotate_left(1);
        }
    }
}

// Wipe every QR candidate, including those after the first complete message.
struct Codes(Vec<Vec<u8>>);

impl Drop for Codes {
    fn drop(&mut self) {
        for code in &mut self.0 {
            wipe(code);
        }
    }
}
