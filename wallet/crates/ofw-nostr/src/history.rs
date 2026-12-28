//! One bounded relay read and the replay schedule from section 10.
//! The driver owns a [session](crate::session::Session) per connection.
//! Give each concurrent or subsequent read a fresh round number.
use crate::{
    channel::{Channel, Scope},
    event::{Event, Id},
    relay::{Client, Relay},
    Error, Result, Text,
};
use std::{cmp::Reverse, collections::BTreeMap, time::Duration};

mod cursor;
mod lookup;
mod replay;
use cursor::Cursor;
pub use lookup::{Decision, Lookup};
pub use replay::Replay;

const CONNECT: Duration = Duration::from_secs(2);
const MAX_EVENTS: usize = 10_000;
const MAX_BYTES: usize = 32 * 1024 * 1024;

/// Why a relay could not show its full history.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    /// The connection or a query failed.
    Relay,
    /// A connected relay missed a query deadline.
    Timeout,
    /// Wrong kind or channel.
    Filter,
    /// An event exceeded the page bound or came after an older event.
    Newer,
    /// Page or retained batch too large.
    Limit,
    /// A further page would exceed the page budget.
    Pages,
    /// Could not verify a boundary second.
    Unchecked,
}

/// Progress of one relay in one read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// Waiting up to two seconds for a connection.
    Connecting,
    /// A page or COUNT is outstanding.
    Reading,
    /// All pages and boundary seconds accounted for.
    Full,
    /// No connection in time, or the relay refused access.
    Unreachable,
    /// An incomplete query or read.
    Failed(Fault),
}

impl Status {
    fn pending(self) -> bool {
        matches!(self, Self::Connecting | Self::Reading)
    }
}

// A late completion from a previous read cannot count as a retry.
#[derive(Default)]
struct Rounds {
    last: Option<u64>,
    active: Option<u64>,
}

impl Rounds {
    fn begin(&mut self, round: u64) -> bool {
        if self.active.is_some() || self.last.is_some_and(|prev| round <= prev) {
            return false;
        }
        self.active = Some(round);
        true
    }

    fn finish(&mut self, channel: &Channel, batch: &Batch) -> Result<()> {
        if !batch.matches(channel) {
            return Err(Error::Unexpected);
        }
        self.retire(batch.round)
    }

    fn retire(&mut self, round: u64) -> Result<()> {
        if self.active != Some(round) {
            return Err(Error::Unexpected);
        }
        self.last = self.active.take();
        Ok(())
    }
}

/// Verified outer JSON retained for one read, including partial results.
/// Keep the canonical bytes so a large number of tiny tags cannot inflate
/// the retained event data beyond the byte budget.
pub struct Batch {
    round: u64,
    channel: Id,
    scope: Scope,
    events: BTreeMap<(u64, Reverse<Id>), Text>,
    bytes: usize,
    complete: bool,
}

impl Batch {
    fn matches(&self, channel: &Channel) -> bool {
        self.channel == channel.id() && self.scope == channel.scope()
    }

    /// At least one full answer, with only full or unreachable peers.
    pub fn complete(&self) -> bool {
        self.complete
    }

    /// Oldest first, highest outer id first within a second.
    pub fn events(&self) -> impl ExactSizeIterator<Item = &Text> {
        self.events.values()
    }

    fn keep(
        &mut self,
        event: Event,
        decrypt: impl FnOnce(&Event) -> bool,
    ) -> std::result::Result<(), Fault> {
        // The verified id commits to the timestamp.
        let key = (event.draft().created_at, Reverse(event.id()));
        if self.events.contains_key(&key) || !decrypt(&event) {
            return Ok(());
        }
        let len = event.json_len();
        if self.events.len() >= MAX_EVENTS || len > MAX_BYTES - self.bytes {
            return Err(Fault::Limit);
        }
        self.events.insert(key, event.json());
        self.bytes += len;
        Ok(())
    }
}

/// One read across all configured relays. Relay numbers are local to the caller.
pub struct Read<'a> {
    channel: &'a Channel,
    connect_by: Duration,
    relays: BTreeMap<usize, Cursor>,
    batch: Batch,
}

impl<'a> Read<'a> {
    /// Begin connecting after opening the live subscriptions on available connections.
    pub fn new(
        channel: &'a Channel,
        relays: impl IntoIterator<Item = usize>,
        round: u64,
        now: Duration,
    ) -> Self {
        Self {
            channel,
            connect_by: now.saturating_add(CONNECT),
            relays: relays
                .into_iter()
                .map(|r| (r, Cursor::new(round)))
                .collect(),
            batch: Batch {
                round,
                channel: channel.id(),
                scope: channel.scope(),
                events: BTreeMap::new(),
                bytes: 0,
                complete: false,
            },
        }
    }

    /// Inspect a relay, including a terminal fault.
    pub fn status(&self, relay: usize) -> Option<Status> {
        Some(self.relays.get(&relay)?.status)
    }

    /// Mark outstanding connections unreachable after two seconds.
    /// Use session deadlines for queries on open connections.
    pub fn tick(&mut self, now: Duration) {
        if now >= self.connect_by {
            for c in self
                .relays
                .values_mut()
                .filter(|c| c.status == Status::Connecting)
            {
                c.status = Status::Unreachable;
            }
        }
    }

    /// Start the first page once a connection is ready.
    pub fn connected(&mut self, relay: usize, now: Duration) -> Result<()> {
        self.tick(now);
        let c = self.relays.get_mut(&relay).ok_or(Error::Unexpected)?;
        if c.status != Status::Connecting {
            return Err(Error::Unexpected);
        }
        c.start();
        Ok(())
    }

    /// Send this once after connection and after each EOSE or COUNT, if present.
    /// Close a finished page in the session before sending the next request.
    pub fn request(&self, relay: usize) -> Option<Client<'_>> {
        self.relays.get(&relay)?.request(self.channel)
    }

    /// Pass a correlated history reply. The hook decides which outer events
    /// decrypt under the channel key. A fault terminates only this relay.
    /// Close any still-open subscription when the relay stops reading.
    pub fn receive(
        &mut self,
        relay: usize,
        reply: Relay,
        decrypt: impl FnOnce(&Event) -> bool,
    ) -> Result<()> {
        let c = self.relays.get_mut(&relay).ok_or(Error::Unexpected)?;
        if let Some(event) = c.receive(self.channel, reply)? {
            if let Err(fault) = self.batch.keep(event, decrypt) {
                c.status = Status::Failed(fault);
            }
        }
        Ok(())
    }

    /// Apply a matching subscription or count timeout from the session.
    pub fn timeout(&mut self, relay: usize, id: &str) -> Result<()> {
        let c = self.relays.get_mut(&relay).ok_or(Error::Unexpected)?;
        if !c.matches(id) {
            return Err(Error::Unexpected);
        }
        c.status = Status::Failed(Fault::Timeout);
        Ok(())
    }

    /// Record a transport, framing or other relay failure.
    pub fn failed(&mut self, relay: usize) -> Result<()> {
        let c = self.relays.get_mut(&relay).ok_or(Error::Unexpected)?;
        if !c.status.pending() {
            return Err(Error::Unexpected);
        }
        c.status = Status::Failed(Fault::Relay);
        Ok(())
    }

    /// Collect the batch when every relay has reached a terminal state.
    pub fn finish(mut self) -> Result<Batch> {
        let mut full = false;
        let mut failed = false;
        for c in self.relays.values() {
            match c.status {
                Status::Full => full = true,
                Status::Unreachable => {}
                Status::Failed(_) => failed = true,
                _ => return Err(Error::Unexpected),
            }
        }
        self.batch.complete = full && !failed;
        Ok(self.batch)
    }
}
