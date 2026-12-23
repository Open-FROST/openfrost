//! Correlate requests on one relay connection. Drop the session on disconnect.
//! Only a caller sending a request can grow the pending sets.
use crate::{
    event::Id,
    relay::{close_frame, Client, Relay},
    Error, Result, Text,
};
use std::{collections::BTreeMap, time::Duration};

/// A request for a bounded worker queue. The frame owns its bytes.
/// No borrowed filter, signing key or channel crosses the queue.
pub struct Prepared {
    frame: Text,
    operation: Operation,
}
crate::redact!(Prepared);

enum Operation {
    Publish(Id),
    Subscribe(String),
    Count(String),
    Close(String),
}

impl Prepared {
    /// Encode and validate before copying the bounded correlation key.
    pub fn new(message: Client<'_>) -> Result<Self> {
        let frame = message.encode()?;
        let operation = match message {
            Client::Event(e) => Operation::Publish(e.id()),
            Client::Req(id, _) => Operation::Subscribe(id.into()),
            Client::Count(id, _) => Operation::Count(id.into()),
            Client::Close(id) => Operation::Close(id.into()),
        };
        Ok(Self { frame, operation })
    }
}

enum Query {
    Stored(Duration),
    Live,
    Count(Duration),
}

/// Work that expired on the caller's monotonic clock.
pub enum Timeout {
    /// No EOSE. Send the included CLOSE frame.
    Subscription(String, Text),
    /// No count response.
    Count(String),
    /// No OK for the given envelope.
    Publish(Id),
}
crate::redact!(Timeout);

/// Open subscriptions, count requests and outstanding publications.
#[derive(Default)]
pub struct Session {
    queries: BTreeMap<String, Query>,
    waiting: BTreeMap<Id, Duration>,
}

impl Session {
    /// Encode and record a request. The absolute deadline covers EOSE, COUNT
    /// or OK. A new REQ with the same id replaces the old subscription.
    pub fn send(&mut self, message: Client<'_>, deadline: Duration) -> Result<Text> {
        self.send_prepared(Prepared::new(message)?, deadline, usize::MAX)
    }

    /// A queued CLOSE can race a timeout, a relay CLOSED or an earlier CLOSE.
    /// An active COUNT with the same id is still a conflict.
    pub fn redundant_close(&self, request: &Prepared) -> bool {
        matches!(&request.operation, Operation::Close(id) if !self.queries.contains_key(id))
    }

    /// Report an expired queued request without registering or sending it.
    /// Discard the included CLOSE for an unsent REQ. A previous subscription
    /// with the same id stays open. A queued CLOSE has no reply timer.
    pub fn unsent_timeout(&self, request: &Prepared) -> Result<Option<Timeout>> {
        if self.conflicts(&request.operation) {
            return Err(Error::Unexpected);
        }
        Ok(match &request.operation {
            Operation::Publish(id) => Some(Timeout::Publish(*id)),
            Operation::Count(id) => Some(Timeout::Count(id.clone())),
            Operation::Subscribe(id) => Some(Timeout::Subscription(id.clone(), close_frame(id))),
            Operation::Close(_) => None,
        })
    }

    fn conflicts(&self, operation: &Operation) -> bool {
        match operation {
            Operation::Publish(id) => self.pending(id),
            Operation::Subscribe(id) => matches!(self.queries.get(id), Some(Query::Count(_))),
            Operation::Count(id) => self.queries.contains_key(id),
            Operation::Close(id) => self.eose(id).is_none(),
        }
    }

    /// Register a queued frame. At capacity only replacements and closes can succeed.
    pub fn send_prepared(
        &mut self,
        request: Prepared,
        deadline: Duration,
        limit: usize,
    ) -> Result<Text> {
        use Operation::*;
        if self.conflicts(&request.operation) {
            return Err(Error::Unexpected);
        }
        let room = self.queries.len() + self.waiting.len() < limit;
        match request.operation {
            Publish(id) if room => {
                self.waiting.insert(id, deadline);
            }
            Subscribe(id) if room || self.queries.contains_key(&id) => {
                self.queries.insert(id, Query::Stored(deadline));
            }
            Count(id) if room => {
                self.queries.insert(id, Query::Count(deadline));
            }
            Close(id) => {
                self.queries.remove(&id);
            }
            _ => return Err(Error::Limit),
        }
        Ok(request.frame)
    }

    /// Bound the next blocking operation by the earliest pending timeout.
    pub fn next_deadline(&self) -> Option<Duration> {
        let queries = self.queries.values().filter_map(|query| match query {
            Query::Count(due) | Query::Stored(due) => Some(*due),
            Query::Live => None,
        });
        queries.chain(self.waiting.values().copied()).min()
    }

    /// Whether this subscription has seen EOSE. None for missing ids and counts.
    pub fn eose(&self, id: &str) -> Option<bool> {
        match self.queries.get(id)? {
            Query::Stored(_) => Some(false),
            Query::Live => Some(true),
            Query::Count(_) => None,
        }
    }

    /// Is an OK still outstanding for this event?
    pub fn pending(&self, id: &Id) -> bool {
        self.waiting.contains_key(id)
    }

    /// Return a correlated reply or an unsolicited NOTICE or AUTH.
    /// Late and unrelated replies leave the pending sets unchanged.
    pub fn receive(&mut self, frame: &[u8]) -> Result<Relay> {
        let reply = Relay::parse(frame)?;
        match &reply {
            Relay::Notice(_) | Relay::Auth(_) => {}
            Relay::Ok(id, ..) if self.waiting.remove(id).is_some() => {}
            Relay::Event(id, _) if self.eose(id).is_some() => {}
            Relay::Eose(id, _) if self.eose(id) == Some(false) => {
                self.queries.insert(id.clone(), Query::Live);
            }
            Relay::Closed(id, _) if self.queries.remove(id).is_some() => {}
            Relay::Count(id, ..) if matches!(self.queries.get(id), Some(Query::Count(_))) => {
                self.queries.remove(id);
            }
            _ => return Err(Error::Unexpected),
        }
        Ok(reply)
    }

    /// Retire each outstanding operation at its deadline. Call before
    /// delivering frames at the same instant. Live subscriptions stay open.
    pub fn tick(&mut self, now: Duration) -> Vec<Timeout> {
        let mut expired = Vec::new();
        self.queries.retain(|id, query| {
            match query {
                Query::Stored(due) if now >= *due => {
                    expired.push(Timeout::Subscription(id.clone(), close_frame(id)));
                }
                Query::Count(due) if now >= *due => expired.push(Timeout::Count(id.clone())),
                _ => return true,
            }
            false
        });
        self.waiting.retain(|id, due| {
            if now < *due {
                return true;
            }
            expired.push(Timeout::Publish(*id));
            false
        });
        expired
    }
}
