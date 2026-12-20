//! Convert one frame at a time into a typed reply.

use crate::Frames;
use ofw_qr::scan::{self, Frame};
use ofw_qr::ur::{Received, UrDecoder, UrMessage};
use ofw_secret::wipe;

const COMPLETE: u8 = 100;

#[cfg(test)]
mod tests;

/// Progress since the last reset.
#[derive(Debug, Clone, Copy, Default, Eq, PartialEq)]
pub struct Progress {
    /// Successful UR part reads, including repeats. Repeats do not advance the estimate.
    pub parts_seen: usize,
    /// Percentage of fragments solved on the last accepted part, or 100 at completion.
    pub estimated_percent: u8,
}

/// Reads a single reply. Reset before starting the next scan.
#[derive(Default)]
pub struct Scanner {
    decoder: UrDecoder,
    progress: Progress,
}

impl Scanner {
    /// Creates an empty scanner.
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the most recent progress, including after completion.
    pub fn progress(&self) -> Progress {
        self.progress
    }

    /// Discards any unfinished message and starts a new scan.
    pub fn reset(&mut self) {
        self.decoder.reset();
        self.progress = Progress::default();
    }

    /// Consumes at most one frame. Returns the first complete UR message once.
    /// Ignores unreadable codes and parts rejected by the decoder.
    /// After completion each poll discards a pending frame until reset.
    /// The caller must check the message type and validate the payload.
    pub fn scan(&mut self, frames: &Frames) -> Option<UrMessage> {
        if self.progress.estimated_percent == COMPLETE {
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
        if self.progress.estimated_percent == COMPLETE {
            return None;
        }
        let accepted = self.decoder.receive(part).ok()?;
        self.progress.parts_seen = self.progress.parts_seen.saturating_add(1);
        match accepted {
            Received::Partial(progress) => {
                // The decoder bounds both counts by MAX_FRAGMENTS and requires a nonzero total.
                let solved = progress.fragments_known * usize::from(COMPLETE);
                self.progress.estimated_percent = (solved / progress.fragments_total) as u8;
                None
            }
            Received::Complete(message) => {
                self.decoder.reset();
                self.progress.estimated_percent = COMPLETE;
                Some(message)
            }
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
