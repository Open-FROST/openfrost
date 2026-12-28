use super::{Fault, Status, MAX_BYTES, MAX_EVENTS};
use crate::{
    channel::Channel,
    event::{Event, Id},
    relay::{Client, Filter, Hints, Reason, Relay},
    Error, Result,
};
use std::collections::BTreeSet;

const PAGE: u32 = 500;
const MAX_PROBE: u32 = MAX_EVENTS as u32 + 1;
// Allow the original page, the overlap and all five doubling probes,
// plus one additional batch of headroom for unrelated traffic.
const MAX_SCAN_BYTES: usize = 8 * MAX_BYTES;
const MAX_PAGES: u32 = 200;

#[derive(Clone, Copy)]
enum Query {
    Page { until: Option<u64>, limit: u32 },
    Count(u64),
}

pub(super) struct Cursor {
    pub status: Status,
    round: u64,
    id: String,
    pages: u32,
    query: Query,
    received: u32,
    scan_left: usize,
    oldest: Option<u64>,
    ids: BTreeSet<Id>,
    fresh: bool,
    more: bool,
}

impl Cursor {
    pub fn new(round: u64) -> Self {
        Self {
            status: Status::Connecting,
            round,
            id: String::new(),
            pages: 0,
            query: Query::Page {
                until: None,
                limit: PAGE,
            },
            received: 0,
            scan_left: MAX_SCAN_BYTES,
            oldest: None,
            ids: BTreeSet::new(),
            fresh: false,
            more: false,
        }
    }

    pub fn start(&mut self) {
        self.status = Status::Reading;
        self.page(None, PAGE);
    }

    fn page(&mut self, until: Option<u64>, limit: u32) {
        if self.pages == MAX_PAGES {
            self.status = Status::Failed(Fault::Pages);
            return;
        }
        self.pages += 1;
        self.id = format!("history-{}-{}", self.round, self.pages);
        self.query = Query::Page { until, limit };
        self.received = 0;
        self.fresh = false;
    }

    pub fn request<'a>(&'a self, channel: &'a Channel) -> Option<Client<'a>> {
        if self.status != Status::Reading {
            return None;
        }
        let mut f = Filter::new(channel);
        Some(match self.query {
            Query::Page { until, limit } => {
                f.until = until;
                f.limit = Some(limit);
                Client::Req(&self.id, f)
            }
            Query::Count(second) => {
                f.since = Some(second);
                f.until = Some(second);
                Client::Count(&self.id, f)
            }
        })
    }

    pub fn matches(&self, id: &str) -> bool {
        self.status == Status::Reading && self.id == id
    }

    pub fn receive(&mut self, channel: &Channel, reply: Relay) -> Result<Option<Event>> {
        match (self.query, reply) {
            (_, Relay::Closed(id, why)) if self.matches(&id) => {
                self.status = self.refusal(why.kind());
            }
            (Query::Page { until, limit }, Relay::Event(id, e)) if self.matches(&id) => {
                match self.observe(channel, &e, until, limit) {
                    Ok(()) => return Ok(Some(e)),
                    Err(fault) => self.status = Status::Failed(fault),
                }
            }
            (Query::Page { until, limit }, Relay::Eose(id, hints)) if self.matches(&id) => {
                self.end(until, limit, hints);
            }
            (Query::Count(second), Relay::Count(id, n, approx)) if self.matches(&id) => {
                self.count(second, n, approx);
            }
            _ => return Err(Error::Unexpected),
        }
        Ok(None)
    }

    fn refusal(&self, reason: Reason) -> Status {
        match self.query {
            Query::Count(_) => Status::Failed(Fault::Unchecked),
            Query::Page { .. }
                if self.pages == 1 && self.received == 0 && reason != Reason::Other =>
            {
                Status::Unreachable
            }
            Query::Page { .. } => Status::Failed(Fault::Relay),
        }
    }

    fn observe(
        &mut self,
        channel: &Channel,
        event: &Event,
        until: Option<u64>,
        limit: u32,
    ) -> std::result::Result<(), Fault> {
        if self.received >= limit {
            return Err(Fault::Limit);
        }
        self.scan_left = self
            .scan_left
            .checked_sub(event.json_len())
            .ok_or(Fault::Limit)?;
        self.received += 1;
        let time = event.draft().created_at;
        if until.is_some_and(|end| time > end) {
            return Err(Fault::Newer);
        }
        channel.check_envelope(event).map_err(|_| Fault::Filter)?;
        if self.oldest.is_some_and(|last| time > last) {
            // The relay broke page order. This matching envelope can
            // still establish a creation in the incomplete batch.
            self.status = Status::Failed(Fault::Newer);
            return Ok(());
        }
        self.boundary(time, event.id())
    }

    fn boundary(&mut self, time: u64, id: Id) -> std::result::Result<(), Fault> {
        // Crossing a second in a newest-first result closes the previous
        // boundary. Count every signed match here, even if decryption fails.
        if self.oldest.is_none_or(|old| time < old) {
            self.oldest = Some(time);
            self.ids.clear();
        }
        if self.ids.len() >= MAX_EVENTS && !self.ids.contains(&id) {
            return Err(Fault::Limit);
        }
        self.fresh |= self.ids.insert(id);
        Ok(())
    }

    fn end(&mut self, until: Option<u64>, limit: u32, hints: Hints) {
        // Overlapping pages may repeat a prefix. A previous "more" still
        // matters until the relay supplies at least one new match.
        self.more = hints.more || (self.more && !self.fresh);
        if hints.auth || self.more && (hints.finish || self.received == 0) {
            self.status = Status::Failed(Fault::Unchecked);
        } else {
            // Even a finish hint can accompany a truncated second.
            self.paginate(until, limit);
        }
    }

    fn paginate(&mut self, until: Option<u64>, limit: u32) {
        let Some(second) = self.oldest else {
            self.status = Status::Full;
            return;
        };
        if self.oldest != until {
            self.page(Some(second), PAGE);
        } else if limit < MAX_PROBE && (limit == PAGE || self.fresh) {
            let longer = (limit * 2).max(self.ids.len() as u32 + 1).min(MAX_PROBE);
            self.page(Some(second), longer);
        } else {
            // Even a single repeated match can fill a new, smaller
            // relay cap. Earlier page sizes cannot prove this second.
            self.request_count(second);
        }
    }

    fn request_count(&mut self, second: u64) {
        self.id = format!("count-{}-{}", self.round, self.pages);
        self.query = Query::Count(second);
    }

    fn count(&mut self, second: u64, n: u64, approx: bool) {
        if approx || n != self.ids.len() as u64 || (second == 0 && self.more) {
            self.status = Status::Failed(Fault::Unchecked);
        } else {
            self.advance(second);
        }
    }

    fn advance(&mut self, second: u64) {
        if let Some(until) = second.checked_sub(1) {
            self.ids.clear();
            self.oldest = None;
            self.page(Some(until), PAGE);
        } else {
            self.status = Status::Full;
        }
    }
}

#[test]
fn scan_ceiling_charges_repeated_and_discarded_envelopes() {
    use crate::relay_tests::{channel, signed};
    let mut c = Cursor::new(1);
    let e = signed(4, 2, "reject");
    c.start();
    c.scan_left = e.json_len();
    assert!(c.observe(&channel(), &e, None, PAGE).is_ok());
    c.page(Some(2), PAGE);
    assert_eq!(c.observe(&channel(), &e, Some(2), PAGE), Err(Fault::Limit));
}
