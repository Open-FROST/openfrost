use super::Batch;
use crate::{
    channel::Channel,
    relay::{Client, Filter},
    Error, Result,
};
use std::time::Duration;

const RETRIES: [u64; 3] = [1, 2, 4];

enum Phase {
    Live,
    Ready(Duration),
    Reading,
    Done,
}

/// Gate lobby sends and held Finish lookups on processing the local data
/// and up to four relay batches. Each read gets its own fresh budget.
pub struct Replay {
    phase: Phase,
    retries: usize,
}

impl Replay {
    /// Begin after processing the database oldest first. Creators missing
    /// their creation must perform the creation search before processing.
    pub fn after_local() -> Self {
        Self {
            phase: Phase::Live,
            retries: 0,
        }
    }

    /// Open on each connection before querying history to avoid a gap.
    pub fn live<'a>(&self, id: &'a str, channel: &'a Channel) -> Client<'a> {
        let mut filter = Filter::new(channel);
        filter.limit = Some(0);
        Client::Req(id, filter)
    }

    /// The caller has arranged live delivery.
    pub fn live_opened(&mut self) -> Result<()> {
        if !matches!(self.phase, Phase::Live) {
            return Err(Error::Unexpected);
        }
        self.phase = Phase::Ready(Duration::ZERO);
        Ok(())
    }

    /// Take the next read once its wait has elapsed.
    pub fn start(&mut self, now: Duration) -> bool {
        if matches!(self.phase, Phase::Ready(at) if now>=at) {
            self.phase = Phase::Reading;
            return true;
        }
        false
    }

    /// Signal that all retained events from this attempt have been processed.
    pub fn processed(&mut self, batch: &Batch, now: Duration) -> Result<()> {
        if !matches!(self.phase, Phase::Reading) {
            return Err(Error::Unexpected);
        }
        self.phase = match RETRIES.get(self.retries) {
            Some(&seconds) if !batch.complete() => {
                self.retries += 1;
                Phase::Ready(now.saturating_add(Duration::from_secs(seconds)))
            }
            _ => Phase::Done,
        };
        Ok(())
    }

    /// The replay gate opens even after four incomplete reads.
    pub fn complete(&self) -> bool {
        matches!(self.phase, Phase::Done)
    }
}
