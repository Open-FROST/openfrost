use super::{Batch, Rounds};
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

/// Gate lobby messages and held Finish lookups on processing the local data
/// and up to four relay batches. A profile only needs the local replay.
pub struct Replay<'a> {
    channel: &'a Channel,
    phase: Phase,
    rounds: Rounds,
    retries: usize,
}

impl<'a> Replay<'a> {
    /// Begin after processing the database oldest first. Creators missing
    /// their creation must perform the creation search before processing.
    pub fn after_local(channel: &'a Channel) -> Self {
        Self {
            channel,
            phase: Phase::Live,
            rounds: Rounds::default(),
            retries: 0,
        }
    }

    /// Open on each connection before querying history to avoid a gap.
    pub fn live<'b>(&'b self, id: &'b str) -> Client<'b> {
        let mut filter = Filter::new(self.channel);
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
    /// Pass the same strictly increasing round number to the new read.
    pub fn start(&mut self, now: Duration, round: u64) -> bool {
        if matches!(self.phase, Phase::Ready(at) if now >= at) && self.rounds.begin(round) {
            self.phase = Phase::Reading;
            return true;
        }
        false
    }

    /// Signal that all retained events from this attempt have been processed.
    pub fn processed(&mut self, batch: &Batch, now: Duration) -> Result<()> {
        self.rounds.finish(self.channel, batch)?;
        self.advance(batch.complete(), now);
        Ok(())
    }

    /// Report a lost batch once, using the round passed to `start`.
    /// This consumes one incomplete attempt. A late batch is stale.
    pub fn lost(&mut self, round: u64, now: Duration) -> Result<()> {
        self.rounds.retire(round)?;
        self.advance(false, now);
        Ok(())
    }

    fn advance(&mut self, complete: bool, now: Duration) {
        self.phase = match RETRIES.get(self.retries) {
            Some(&seconds) if !complete => {
                self.retries += 1;
                Phase::Ready(now.saturating_add(Duration::from_secs(seconds)))
            }
            _ => Phase::Done,
        };
    }

    pub(crate) fn matches(&self, channel: &Channel) -> bool {
        self.channel.id() == channel.id() && self.channel.scope() == channel.scope()
    }

    /// The replay gate opens even after four incomplete reads.
    pub fn complete(&self) -> bool {
        matches!(self.phase, Phase::Done)
    }
}
