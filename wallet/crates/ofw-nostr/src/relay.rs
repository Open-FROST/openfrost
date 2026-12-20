//! Bounded NIP-01 text frames for one coordination channel per filter.
use crate::{
    channel::Channel,
    event::{self, Event, Id},
    Error, Result, Text,
};
use ofw_json::Quoted;
use std::fmt::Write;

mod parse;

const ID_CHARS: usize = 64;
// Even a surrogate pair takes at most twelve JSON bytes per scalar.
const ESCAPED_ID: usize = ID_CHARS * 12 + 2;
const ENVELOPE: usize = 1024;
/// Maximum text frame in bytes, including the subscription and JSON syntax.
pub const MAX_FRAME: usize = event::LIMITS.max_bytes + ENVELOPE;

fn check_id(id: &str) -> Result<()> {
    if id.is_empty() {
        Err(Error::Message)
    } else if id.chars().count() > ID_CHARS {
        Err(Error::Limit)
    } else {
        Ok(())
    }
}

/// Channel filter with optional inclusive Unix times and initial result limit.
#[derive(Clone, Copy)]
pub struct Filter<'a> {
    /// Channel supplying the kind and h tag.
    pub channel: &'a Channel,
    /// Earliest second to include.
    pub since: Option<u64>,
    /// Latest second to include.
    pub until: Option<u64>,
    /// Maximum stored events requested. Zero requests live events alone.
    pub limit: Option<u32>,
}

impl<'a> Filter<'a> {
    /// Match the entire channel.
    pub fn new(channel: &'a Channel) -> Self {
        Self {
            channel,
            since: None,
            until: None,
            limit: None,
        }
    }

    fn json(self) -> Result<String> {
        if matches!((self.since, self.until), (Some(a), Some(b)) if a > b) {
            return Err(Error::Message);
        }
        let mut out = self.channel.filter();
        out.pop();
        for (key, value) in [
            ("since", self.since),
            ("until", self.until),
            ("limit", self.limit.map(u64::from)),
        ] {
            if let Some(n) = value {
                write!(out, r#","{key}":{n}"#).map_err(|_| Error::Message)?;
            }
        }
        out.push('}');
        Ok(out)
    }
}

/// A single outgoing message.
#[derive(Clone, Copy)]
pub enum Client<'a> {
    /// Publish a signed envelope.
    Event(&'a Event),
    /// Subscribe under this id.
    Req(&'a str, Filter<'a>),
    /// End a subscription.
    Close(&'a str),
    /// Ask for the size of a matching set.
    Count(&'a str, Filter<'a>),
}

impl Client<'_> {
    /// Serialize one text frame. Events already obey the event size bound.
    pub fn encode(self) -> Result<Text> {
        let (verb, id, filter) = match self {
            Self::Event(event) => return event.framed_json(r#"["EVENT","#, "]"),
            Self::Req(id, f) => ("REQ", id, f),
            Self::Close(id) => {
                check_id(id)?;
                return Ok(close_frame(id));
            }
            Self::Count(id, f) => ("COUNT", id, f),
        };
        check_id(id)?;
        Ok(format!(r#"["{verb}",{},{}]"#, Quoted(id), filter.json()?).into())
    }
}

pub(crate) fn close_frame(id: &str) -> Text {
    format!(r#"["CLOSE",{}]"#, Quoted(id)).into()
}

/// Refusal prefixes used in history completeness decisions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// The relay requires authentication.
    AuthRequired,
    /// The relay restricts access.
    Restricted,
    /// The relay blocks this request.
    Blocked,
    /// Any other response.
    Other,
}

/// Untrusted relay explanation, with optional prefix-specific data.
pub struct Explanation {
    /// Full reason string.
    pub message: String,
    /// Optional additional string.
    pub params: Option<String>,
}
crate::redact!(Explanation);

impl Explanation {
    /// Match the exact prefix, including its trailing colon.
    pub fn kind(&self) -> Reason {
        match self.message.split_once(':') {
            Some(("auth-required", _)) => Reason::AuthRequired,
            Some(("restricted", _)) => Reason::Restricted,
            Some(("blocked", _)) => Reason::Blocked,
            _ => Reason::Other,
        }
    }
}

/// NIP-67 hints about stored events. Live delivery continues after EOSE.
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hints {
    /// The relay reports that it sent every match.
    pub finish: bool,
    /// The relay reports additional matches.
    pub more: bool,
    /// Authentication may reveal more matches.
    pub auth: bool,
}

/// A structurally valid incoming message. Correlate it with the open request before use.
pub enum Relay {
    /// Subscription id and verified event.
    Event(String, Event),
    /// Published event id, acceptance and explanation.
    Ok(Id, bool, Explanation),
    /// End of stored events. Live delivery continues.
    Eose(String, Hints),
    /// The relay ended this request.
    Closed(String, Explanation),
    /// Diagnostic text.
    Notice(String),
    /// Authentication challenge. The caller chooses whether to authenticate.
    Auth(String),
    /// Query id, result and whether the relay marked it approximate.
    Count(String, u64, bool),
}
crate::redact!(Relay);
