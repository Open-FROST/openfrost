use super::{Batch, Rounds};
use crate::{
    channel::{Channel, Scope},
    creation::{Owners, Wallet},
    event::Id,
    inner::Body,
    Error, Result,
};
use std::{cmp::Reverse, time::Duration};

const ATTEMPTS: u8 = 6;
const FIRST: Duration = Duration::from_secs(2);
const MAX_DELAY: Duration = Duration::from_secs(60);

fn backoff(delay: Duration) -> Duration {
    delay.saturating_mul(2).min(MAX_DELAY)
}

/// Progress of a creator's search.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// Start a lookup at or after this time.
    Ready(Duration),
    /// Waiting for a relay batch.
    Reading,
    /// Keep this first accepted inner creation id.
    Use(Id),
    /// The creator may now publish its own data.
    Publish,
    /// A publication has taken the one available permission.
    Publishing,
}
crate::redact!(Decision);

/// A creator searches before processing other messages. The caller retains
/// the batches for replay and supplies any local or live envelopes.
pub struct Lookup<'a> {
    channel: &'a Channel,
    wallet: Option<&'a Wallet<'a>>,
    decision: Decision,
    // Keep just the replay position and inner id across incomplete reads.
    candidate: Option<((u64, Reverse<Id>), Id)>,
    attempts: u8,
    rounds: Rounds,
    delay: Duration,
}

impl<'a> Lookup<'a> {
    /// A signing creator must supply its exact share assignments.
    pub fn new(channel: &'a Channel, wallet: Option<&'a Wallet<'a>>) -> Result<Self> {
        match channel.scope() {
            Scope::Signing(None) => {
                let Some(Owners::Exact(owners)) = wallet.map(|w| &w.owners) else {
                    return Err(Error::Event);
                };
                crate::message::check_participants(owners)?;
            }
            Scope::Keygen(_) | Scope::Recovery(_) => {}
            Scope::Signing(Some(_)) | Scope::Protocol => return Err(Error::Event),
        }
        Ok(Self {
            channel,
            wallet,
            decision: Decision::Ready(Duration::ZERO),
            candidate: None,
            attempts: 0,
            rounds: Rounds::default(),
            delay: FIRST,
        })
    }

    pub(crate) fn authorize(&mut self, channel: &Channel, inner: &crate::event::Event) -> bool {
        let allowed = self.decision == Decision::Publish
            && self.channel.id() == channel.id()
            && self.channel.scope() == channel.scope()
            && self
                .channel
                .read_inner(inner, self.wallet)
                .is_ok_and(|message| {
                    matches!(
                        message.body,
                        Body::KeygenCreation(Some(_))
                            | Body::RecoveryCreation(Some(_))
                            | Body::SigningCreation(_)
                    )
                });
        if allowed {
            self.decision = Decision::Publishing;
        }
        allowed
    }

    /// Inspect the current decision. Publish remains revocable until publication starts.
    pub fn decision(&self) -> Decision {
        self.decision
    }

    /// Accept the first valid local or live creation. Later messages cannot
    /// displace that choice. Supply local envelopes oldest first.
    pub fn observe(&mut self, json: &[u8]) {
        if matches!(self.decision, Decision::Use(_) | Decision::Publishing) {
            return;
        }
        if let Some(id) = self.creation(json) {
            self.decision = Decision::Use(self.candidate.map_or(id, |(_, known)| known));
        }
    }

    fn creation(&self, json: &[u8]) -> Option<Id> {
        let (event, inner) = self.channel.receive(json, self.wallet).ok()?;
        matches!(
            inner.body,
            Body::KeygenCreation(_) | Body::RecoveryCreation(_) | Body::SigningCreation(_)
        )
        .then_some(event.id())
    }

    /// Take one due lookup. Only one attempt may be outstanding.
    /// Pass the same strictly increasing round number to the new read.
    pub fn start(&mut self, now: Duration, round: u64) -> bool {
        if matches!(self.decision, Decision::Ready(at) if now >= at) && self.rounds.begin(round) {
            self.decision = Decision::Reading;
            self.attempts += 1;
            return true;
        }
        false
    }

    /// Inspect the batch in replay order, even if the read was incomplete.
    /// The next wait begins when this lookup finishes.
    pub fn finish(&mut self, batch: &Batch, now: Duration) -> Result<()> {
        self.rounds.finish(self.channel, batch)?;
        // Live delivery can win while the matching read is in flight.
        if matches!(self.decision, Decision::Use(_)) {
            return Ok(());
        }
        for (&position, event) in &batch.events {
            if self.candidate.is_some_and(|(known, _)| known <= position) {
                break;
            }
            if let Some(id) = self.creation(event.as_bytes()) {
                self.candidate = Some((position, id));
                break;
            }
        }
        self.advance(batch.complete(), now);
        Ok(())
    }

    /// Count a lost batch as one incomplete attempt. Keep any known creation.
    /// Pass the round from `start` only when no batch can be processed.
    pub fn lost(&mut self, round: u64, now: Duration) -> Result<()> {
        self.rounds.retire(round)?;
        if self.decision == Decision::Reading {
            self.advance(false, now);
        }
        Ok(())
    }

    fn advance(&mut self, complete: bool, now: Duration) {
        if complete || self.attempts == ATTEMPTS {
            self.decision = self
                .candidate
                .map_or(Decision::Publish, |(_, id)| Decision::Use(id));
        } else {
            self.decision = Decision::Ready(now.saturating_add(self.delay));
            self.delay = backoff(self.delay);
        }
    }
}

#[test]
fn retry_delay_is_capped_even_though_the_sixth_failure_ends_the_search() {
    assert_eq!(backoff(Duration::from_secs(32)), Duration::from_secs(60));
    assert_eq!(backoff(Duration::MAX), Duration::from_secs(60));
}
