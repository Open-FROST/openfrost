//! Correlate requests on one relay connection. Drop the session on disconnect.
//! Only a caller sending a request can grow the pending sets.
use crate::{
    event::Id,
    relay::{close_frame, Client, Relay},
    Error, Result, Text,
};
use std::{collections::BTreeMap, time::Duration};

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
        let frame = message.encode()?;
        match message {
            Client::Event(e) if !self.pending(&e.id()) => {
                self.waiting.insert(e.id(), deadline);
            }
            Client::Req(id, _) if !matches!(self.queries.get(id), Some(Query::Count(_))) => {
                self.queries.insert(id.into(), Query::Stored(deadline));
            }
            Client::Count(id, _) if !self.queries.contains_key(id) => {
                self.queries.insert(id.into(), Query::Count(deadline));
            }
            Client::Close(id) if self.eose(id).is_some() => {
                self.queries.remove(id);
            }
            _ => return Err(Error::Unexpected),
        }
        Ok(frame)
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
