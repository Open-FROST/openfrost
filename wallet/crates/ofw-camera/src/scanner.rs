//! Convert one frame at a time into a typed reply.

use crate::{frames::Slot, Frames};
use ofw_qr::scan::{self, Frame};
use ofw_qr::ur::{self, Received, UrDecoder, UrMessage};
use ofw_secret::wipe;
use std::sync::{Arc, Mutex, Weak};

const COMPLETE: u8 = 100;
// Give an animation the same grace period as the decoder gives foreign parts.
const STALLED_FRAMES: usize = ur::SWITCH_AFTER_PARTS;

#[cfg(test)]
mod tests;

/// Current phase of a single reply scan.
#[derive(Debug, Clone, Copy, Default, Eq, PartialEq)]
pub enum State {
    /// Waiting for a different reply from the last one delivered.
    #[default]
    Idle,
    /// The decoder has an unfinished multipart reply.
    Collecting,
    /// A reply has been delivered. Call [`Scanner::reset`] to accept another.
    Complete,
}

/// Progress for the current scan. A standalone takeover starts a fresh count.
#[derive(Debug, Clone, Copy, Default, Eq, PartialEq)]
pub struct Progress {
    /// Accepted UR part reads, including repeats of an active multipart scan.
    pub parts_seen: usize,
    /// Percentage of fragments solved, or 100 at completion.
    pub estimated_percent: u8,
}

/// Reads a single reply. Reset before starting the next scan.
#[derive(Default)]
pub struct Scanner {
    decoder: UrDecoder,
    progress: Progress,
    fragments: Option<ur::Progress>,
    stalled_frames: usize,
    state: State,
    previous: Option<[u8; 32]>,
    slot: Weak<Mutex<Slot>>,
}

impl Scanner {
    /// Creates an empty scanner with no previous reply.
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the current phase.
    pub fn state(&self) -> State {
        self.state
    }

    /// Returns the most recent progress, including after completion.
    pub fn progress(&self) -> Progress {
        self.progress
    }

    /// Clears pending input and progress. Keeps the previous reply's fingerprint
    /// so a code still in view cannot complete the next exchange.
    pub fn reset(&mut self) {
        if let Some(slot) = self.slot.upgrade() {
            Frames(slot).read(|_, _, _| ());
        }
        self.clear_progress();
    }

    fn clear_progress(&mut self) {
        self.decoder.reset();
        self.progress = Progress::default();
        self.fragments = None;
        self.stalled_frames = 0;
        self.state = State::Idle;
    }

    /// Consumes at most one frame. A standalone reply can replace a multipart
    /// scan after eight frames without progress. New fragments take priority.
    /// After completion each poll discards a pending frame until reset.
    /// The caller must check the message type and validate the payload.
    pub fn scan(&mut self, frames: &Frames) -> Option<UrMessage> {
        self.slot = Arc::downgrade(&frames.0);
        if self.state == State::Complete {
            frames.read(|_, _, _| ());
            return None;
        }
        let codes = frames.read(|pixels, width, height| {
            let frame = Frame::new(pixels, width, height, width).ok()?;
            Some(Codes(scan::read(&frame)))
        })??;
        self.receive_frame(&codes.0)
    }

    fn receive_frame(&mut self, parts: &[impl AsRef<[u8]>]) -> Option<UrMessage> {
        if self.state == State::Complete {
            return None;
        }
        let mut fallback = Standalone(None);
        if self.state == State::Collecting {
            self.stalled_frames = self.stalled_frames.saturating_add(1);
        }
        for part in parts {
            match self.decoder.receive(part.as_ref()) {
                Ok(Received::Partial(progress)) => self.record(progress),
                Ok(Received::Complete(message)) if self.decoder.has_active() => {
                    fallback.consider(message, self.previous);
                }
                Ok(Received::Complete(message)) => {
                    if let Some(reply) = self.finish(message) {
                        return Some(reply);
                    }
                }
                // Rejected parts preserve the decoder. Failed reassembly resets it.
                Err(_) if !self.decoder.has_active() => self.clear_progress(),
                Err(_) => {}
            }
        }
        self.finish_if_stalled(fallback)
    }

    fn finish_if_stalled(&mut self, mut fallback: Standalone) -> Option<UrMessage> {
        if self.stalled_frames < STALLED_FRAMES {
            return None;
        }
        let reply = fallback.0.take()?;
        self.clear_progress();
        self.finish(reply)
    }

    fn record(&mut self, progress: ur::Progress) {
        // Repeated parts count as sightings. A rounded percentage can hide a new fragment.
        if self.fragments != Some(progress) {
            self.stalled_frames = 0;
            self.fragments = Some(progress);
        }
        self.state = State::Collecting;
        self.progress.parts_seen = self.progress.parts_seen.saturating_add(1);
        let solved = progress.fragments_known * usize::from(COMPLETE);
        self.progress.estimated_percent = (solved / progress.fragments_total) as u8;
    }

    fn finish(&mut self, mut message: UrMessage) -> Option<UrMessage> {
        let fingerprint = message.fingerprint();
        if self.previous == Some(fingerprint) {
            wipe(&mut message.payload);
            self.clear_progress();
            return None;
        }
        self.previous = Some(fingerprint);
        self.state = State::Complete;
        self.progress.parts_seen = self.progress.parts_seen.saturating_add(1);
        self.progress.estimated_percent = COMPLETE;
        Some(message)
    }
}

// A later code in this frame can still advance or complete the animation.
struct Standalone(Option<UrMessage>);

impl Standalone {
    fn consider(&mut self, mut message: UrMessage, previous: Option<[u8; 32]>) {
        if self.0.is_none() && Some(message.fingerprint()) != previous {
            self.0 = Some(message);
        } else {
            wipe(&mut message.payload);
        }
    }
}

impl Drop for Standalone {
    fn drop(&mut self) {
        if let Some(message) = &mut self.0 {
            wipe(&mut message.payload);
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
