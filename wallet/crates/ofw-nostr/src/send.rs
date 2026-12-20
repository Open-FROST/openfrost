//! One publication across a relay set. The driver sends every request
//! through its relay session and drains local effects after each change.
use crate::{
    channel::{Channel, Scope},
    event::{Event, Id},
    history::{Lookup, Replay},
    inner::{Body, CHAT, CREATION, PROFILE, RECEIVE},
    relay::{Client, Relay},
    Error, Result,
};
use std::collections::BTreeMap;

/// Which history condition must hold before publishing.
pub enum Gate<'a, 'channel> {
    /// Ordinary signing channel or private subchannel traffic.
    Open,
    /// Profiles need local replay. Lobby messages wait for relay replay too.
    Lobby(&'a Replay<'channel>),
    /// A creator first searches for a matching creation.
    Creation(&'a mut Lookup<'channel>),
}

impl Gate<'_, '_> {
    fn check(self, channel: &Channel, inner: &Event) -> Result<()> {
        let allowed = match (inner.draft().kind, channel.scope(), self) {
            (CREATION, _, Self::Creation(search)) => search.authorize(channel, inner),
            (CREATION, _, _) => false,
            (kind, Scope::Keygen(_) | Scope::Recovery(_), Self::Lobby(replay)) => {
                replay.matches(channel) && (kind == PROFILE || replay.complete())
            }
            (_, Scope::Signing(_) | Scope::Protocol, Self::Open) => true,
            _ => false,
        };
        if !allowed {
            return Err(Error::Unexpected);
        }
        if inner.draft().kind != CREATION
            && matches!(channel.read_inner(inner, None)?.body, Body::InvalidStart)
        {
            return Err(Error::Event);
        }
        Ok(())
    }
}

/// State of this publication at one relay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Delivery {
    /// A request remains to be sent.
    Queued,
    /// Waiting for an OK.
    Waiting,
    /// The relay accepted the envelope.
    Accepted,
    /// The relay declined the envelope.
    Rejected,
    /// Transport failed.
    Failed,
    /// The caller's OK deadline passed.
    TimedOut,
}

/// One action for the caller. The state machine never writes storage.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    /// Show chat or a shared address immediately, under this inner id.
    Pending(Id),
    /// Record the accepted chat or address inner id.
    Record(Id),
    /// Apply the accepted message locally.
    Apply,
    /// No relay accepted. Remove this outer id from local storage.
    Purge(Id),
}
crate::redact!(Effect);

/// A single attempt to send the same signed envelope to every configured relay.
pub struct Publication<'a> {
    outer: &'a Event,
    relays: BTreeMap<usize, Delivery>,
    remaining: usize,
    accepted: bool,
    pending: Option<Id>,
    success: Effect,
    outcome: Option<Effect>,
}

impl<'a> Publication<'a> {
    /// Pass a locally sealed envelope. Opening it binds pending state to
    /// the actual inner kind and id. Drain effects even with no relays.
    pub fn new(
        channel: &Channel,
        outer: &'a Event,
        relays: impl IntoIterator<Item = usize>,
        gate: Gate<'_, '_>,
    ) -> Result<Self> {
        let inner = channel.decrypt(outer)?;
        gate.check(channel, &inner)?;
        let pending = match (channel.scope(), inner.draft().kind) {
            (Scope::Signing(_), CHAT | RECEIVE) => Some(inner.id()),
            _ => None,
        };
        let relays: BTreeMap<_, _> = relays.into_iter().map(|r| (r, Delivery::Queued)).collect();
        let remaining = relays.len();
        Ok(Self {
            outer,
            relays,
            remaining,
            accepted: false,
            pending,
            success: pending.map_or(Effect::Apply, Effect::Record),
            outcome: (remaining == 0).then_some(Effect::Purge(outer.id())),
        })
    }

    /// Take each request once, even after another relay accepts.
    /// Report a send failure with [`Self::failed`].
    pub fn next_request(&mut self) -> Option<(usize, Client<'a>)> {
        let (&relay, state) = self
            .relays
            .iter_mut()
            .find(|(_, s)| **s == Delivery::Queued)?;
        *state = Delivery::Waiting;
        Some((relay, Client::Event(self.outer)))
    }

    /// Inspect a single relay.
    pub fn delivery(&self, relay: usize) -> Option<Delivery> {
        self.relays.get(&relay).copied()
    }

    /// Apply an OK only to its matching envelope and relay.
    pub fn receive(&mut self, relay: usize, reply: &Relay) -> Result<()> {
        let Relay::Ok(id, accepted, _) = reply else {
            return Err(Error::Unexpected);
        };
        let status = if *accepted {
            Delivery::Accepted
        } else {
            Delivery::Rejected
        };
        self.settle(relay, *id, status)
    }

    /// Report a failed send or lost connection, even before taking the request.
    pub fn failed(&mut self, relay: usize) -> Result<()> {
        self.settle(relay, self.outer.id(), Delivery::Failed)
    }

    /// Forward a matching session publication timeout.
    pub fn timeout(&mut self, relay: usize, id: Id) -> Result<()> {
        self.settle(relay, id, Delivery::TimedOut)
    }

    fn settle(&mut self, relay: usize, id: Id, outcome: Delivery) -> Result<()> {
        let state = self.relays.get_mut(&relay).ok_or(Error::Unexpected)?;
        let failed_before_send = *state == Delivery::Queued && outcome == Delivery::Failed;
        if id != self.outer.id() || (*state != Delivery::Waiting && !failed_before_send) {
            return Err(Error::Unexpected);
        }
        *state = outcome;
        self.remaining -= 1;
        if outcome == Delivery::Accepted && !self.accepted {
            self.accepted = true;
            self.outcome = Some(self.success);
        } else if self.done() && !self.accepted {
            self.outcome = Some(Effect::Purge(id));
        }
        Ok(())
    }

    /// Every relay has accepted, declined, failed or timed out.
    pub fn done(&self) -> bool {
        self.remaining == 0
    }

    /// Drain until None. Each action is emitted at most once.
    pub fn take_effect(&mut self) -> Option<Effect> {
        self.pending
            .take()
            .map(Effect::Pending)
            .or_else(|| self.outcome.take())
    }
}
