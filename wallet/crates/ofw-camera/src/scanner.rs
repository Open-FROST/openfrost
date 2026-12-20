//! Convert one frame at a time into a typed reply.

use crate::{frames::Slot, Frames};
use ofw_qr::scan::{self, Frame};
use ofw_qr::ur::{Received, UrDecoder, UrMessage};
use ofw_secret::wipe;
use std::sync::{Arc, Mutex, Weak};

const COMPLETE: u8 = 100;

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

/// Progress since the last reset or failed reassembly.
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
        self.state = State::Idle;
    }

    /// Consumes at most one frame. While collecting, skips standalone replies.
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
        codes.0.iter().find_map(|part| self.receive(part))
    }

    fn receive(&mut self, part: &[u8]) -> Option<UrMessage> {
        if self.state == State::Complete {
            return None;
        }
        match self.decoder.receive(part) {
            Ok(Received::Partial(progress)) => {
                self.state = State::Collecting;
                self.progress.parts_seen = self.progress.parts_seen.saturating_add(1);
                // The decoder bounds both counts and requires a nonzero total.
                let solved = progress.fragments_known * usize::from(COMPLETE);
                self.progress.estimated_percent = (solved / progress.fragments_total) as u8;
                None
            }
            Ok(Received::Complete(message)) => self.finish(message),
            Err(_) => {
                // Invalid frames leave the decoder active. Failed reassembly resets it.
                if !self.decoder.has_active() {
                    self.clear_progress();
                }
                None
            }
        }
    }

    fn finish(&mut self, mut message: UrMessage) -> Option<UrMessage> {
        // A standalone completion (including a 1-1 part) leaves a multipart
        // decoder active. Keep reading the other candidates in the same frame.
        if self.decoder.has_active() {
            wipe(&mut message.payload);
            return None;
        }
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

// Wipe every QR candidate, including those after the first complete message.
struct Codes(Vec<Vec<u8>>);

impl Drop for Codes {
    fn drop(&mut self) {
        for code in &mut self.0 {
            wipe(code);
        }
    }
}
