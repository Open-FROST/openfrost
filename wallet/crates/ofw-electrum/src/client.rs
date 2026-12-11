//! This module implements [`ElectrumClient`] with request-ID checks and subscription multiplexing.

use std::collections::{BTreeSet, VecDeque};
use std::fmt;
use std::io::{Read, Write};
use std::time::{Duration, Instant};

use ofw_json::{Limits as JsonLimits, Number, Value};

use crate::parse::{parse_server_version, ELECTRUM_PROTOCOL_VERSION};
use crate::rpc_frame::{parse_incoming_frame, IncomingFrame, RawNotification};
use crate::wire::{deadline_from_duration, LineStream, StreamTimeout};
use crate::{ElectrumError, ElectrumLimits, Notification, ScriptHash};

/// Constant privacy-preserving client software label sent during `server.version`.
const CLIENT_NAME: &str = "OpenFROST";

/// `ElectrumClient` speaks Electrum v1.4 JSON-RPC over any bounded stream.
///
/// Interleaved server notifications for active subscriptions queue in arrival order during RPC
/// calls. Any framing error, batch array, ID mismatch, unsolicited notification or mid-line
/// timeout poisons the client closed.
pub struct ElectrumClient<S> {
    wire: LineStream<S>,
    limits: ElectrumLimits,
    request_timeout: Duration,
    next_id: u64,
    server_version: (String, String),
    headers_subscribed: bool,
    subscribed: BTreeSet<ScriptHash>,
    pending_notifications: VecDeque<Notification>,
    closed: bool,
}

impl<S> ElectrumClient<S> {
    /// `server_version` returns the negotiated `(server_software, protocol_version)` pair.
    pub fn server_version(&self) -> (&str, &str) {
        (&self.server_version.0, &self.server_version.1)
    }

    /// `is_closed` reports whether the client has been poisoned or closed.
    pub fn is_closed(&self) -> bool {
        self.closed || self.wire.is_closed()
    }

    /// `stream` borrows the underlying transport stream.
    pub fn stream(&self) -> &S {
        self.wire.get_ref()
    }

    /// Returns the configured per-call request timeout duration.
    pub(crate) fn request_timeout(&self) -> Duration {
        self.request_timeout
    }

    /// Borrows the internal wire stream for transport shutdown.
    pub(crate) fn wire_mut(&mut self) -> &mut LineStream<S> {
        &mut self.wire
    }

    /// `drain_notifications` removes and returns all currently queued notifications in order.
    pub fn drain_notifications(&mut self) -> Vec<Notification> {
        self.pending_notifications.drain(..).collect()
    }

    /// Marks the client and its underlying wire stream closed.
    pub(crate) fn poison(&mut self) {
        self.closed = true;
        self.wire.close();
    }

    /// Returns the `ofw-json` limits clamped to `max_line_bytes`.
    fn json_limits(&self) -> JsonLimits {
        JsonLimits {
            max_bytes: self.limits.json.max_bytes.min(self.limits.max_line_bytes),
            ..self.limits.json
        }
    }

    /// Checks whether `raw` matches an active header or scripthash subscription.
    fn accept_notification(&self, raw: RawNotification) -> Result<Notification, ElectrumError> {
        match raw {
            RawNotification::Header(tip) if self.headers_subscribed => {
                Ok(Notification::Header(tip))
            }
            RawNotification::ScriptHash { scripthash, status }
                if self.subscribed.contains(&scripthash) =>
            {
                Ok(Notification::ScriptHash { scripthash, status })
            }
            _ => Err(ElectrumError::UnsolicitedSubscription),
        }
    }

    /// Returns `self.limits` for method parsers.
    pub(crate) fn limits(&self) -> ElectrumLimits {
        self.limits
    }

    /// Returns whether `blockchain.headers.subscribe` is active.
    pub(crate) fn headers_subscribed(&self) -> bool {
        self.headers_subscribed
    }

    /// Updates the active header-subscription flag.
    pub(crate) fn set_headers_subscribed(&mut self, active: bool) {
        self.headers_subscribed = active;
    }

    /// Inserts a scripthash into the subscribed set and reports whether it was new.
    pub(crate) fn insert_subscribed(&mut self, scripthash: ScriptHash) -> bool {
        self.subscribed.insert(scripthash)
    }

    /// Removes a scripthash from the subscribed set.
    pub(crate) fn remove_subscribed(&mut self, scripthash: &ScriptHash) {
        self.subscribed.remove(scripthash);
    }
}

impl<S: Read + Write + StreamTimeout> ElectrumClient<S> {
    /// `from_stream` wraps `stream` and completes the `server.version` v1.4 handshake.
    ///
    /// # Errors
    ///
    /// Handshake, framing, timeout or protocol failures poison the stream and return
    /// [`ElectrumError`].
    pub fn from_stream(
        stream: S,
        request_timeout: Duration,
        limits: ElectrumLimits,
    ) -> Result<Self, ElectrumError> {
        let mut client = Self {
            wire: LineStream::new(stream, limits.max_line_bytes),
            limits,
            request_timeout,
            next_id: 1,
            server_version: (String::new(), String::new()),
            headers_subscribed: false,
            subscribed: BTreeSet::new(),
            pending_notifications: VecDeque::new(),
            closed: false,
        };
        let params = vec![
            Value::String(CLIENT_NAME.to_owned()),
            Value::String(ELECTRUM_PROTOCOL_VERSION.to_owned()),
        ];
        let result = client.call("server.version", params)?;
        client.server_version = parse_server_version(&result).inspect_err(|_| client.poison())?;
        Ok(client)
    }

    /// `poll_notification` returns the next queued notification or waits up to `wait` for one.
    ///
    /// An idle timeout with zero received bytes returns `Ok(None)` without closing the stream.
    /// A mid-line timeout poisons the client closed and returns [`ElectrumError::TimedOut`].
    pub fn poll_notification(
        &mut self,
        wait: Duration,
    ) -> Result<Option<Notification>, ElectrumError> {
        if self.is_closed() {
            return Err(ElectrumError::Closed);
        }
        if let Some(queued) = self.pending_notifications.pop_front() {
            return Ok(Some(queued));
        }
        let Some(line) = self.wire.poll_line(wait).inspect_err(|_| self.poison())? else {
            return Ok(None);
        };
        let frame =
            parse_incoming_frame(&line, self.json_limits(), None).inspect_err(|_| self.poison())?;
        match frame {
            IncomingFrame::Notification(raw) => {
                let notif = self
                    .accept_notification(raw)
                    .inspect_err(|_| self.poison())?;
                Ok(Some(notif))
            }
            IncomingFrame::Response(_) => {
                self.poison();
                Err(ElectrumError::IdMismatch)
            }
        }
    }

    /// Sends one JSON-RPC request and reads until its matching reply arrives before `request_timeout`.
    pub(crate) fn call(
        &mut self,
        method: &str,
        params: Vec<Value>,
    ) -> Result<Value, ElectrumError> {
        if self.is_closed() {
            return Err(ElectrumError::Closed);
        }
        let id = self.take_next_id()?;
        let deadline = deadline_from_duration(self.request_timeout);
        let encoded = encode_request(id, method, params);
        self.wire
            .write_line_until(encoded.as_bytes(), deadline)
            .inspect_err(|_| self.poison())?;
        self.read_call_response(id, deadline)
    }

    /// Allocates the next monotonic request ID or poisons on overflow.
    fn take_next_id(&mut self) -> Result<u64, ElectrumError> {
        let id = self.next_id;
        let Some(next) = id.checked_add(1) else {
            self.poison();
            return Err(ElectrumError::Closed);
        };
        self.next_id = next;
        Ok(id)
    }

    /// Reads lines until `expected_id` arrives, queueing subscribed notifications within limits.
    fn read_call_response(
        &mut self,
        expected_id: u64,
        deadline: Instant,
    ) -> Result<Value, ElectrumError> {
        let mut seen_this_call: usize = 0;
        loop {
            let line = self
                .wire
                .read_line_until(deadline)
                .inspect_err(|_| self.poison())?;
            let frame = parse_incoming_frame(&line, self.json_limits(), Some(expected_id))
                .inspect_err(|_| self.poison())?;
            match frame {
                IncomingFrame::Response(payload) => return payload,
                IncomingFrame::Notification(raw) => {
                    self.queue_interleaved(raw, &mut seen_this_call)?;
                }
            }
        }
    }

    /// Validates and enqueues one interleaved notification, poisoning on flood or unsolicited push.
    fn queue_interleaved(
        &mut self,
        raw: RawNotification,
        seen_this_call: &mut usize,
    ) -> Result<(), ElectrumError> {
        let notif = self
            .accept_notification(raw)
            .inspect_err(|_| self.poison())?;
        *seen_this_call += 1;
        if *seen_this_call > self.limits.max_notifications_per_call
            || self.pending_notifications.len() >= self.limits.max_queued_notifications
        {
            self.poison();
            return Err(ElectrumError::TooManyNotifications);
        }
        self.pending_notifications.push_back(notif);
        Ok(())
    }
}

impl<S> fmt::Debug for ElectrumClient<S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ElectrumClient")
            .field("server_version", &self.server_version)
            .field("headers_subscribed", &self.headers_subscribed)
            .field("subscribed_count", &self.subscribed.len())
            .field("queued_notifications", &self.pending_notifications.len())
            .field("closed", &self.is_closed())
            .finish()
    }
}

/// Encodes one compact single-line JSON-RPC 2.0 request object.
fn encode_request(id: u64, method: &str, params: Vec<Value>) -> String {
    Value::Object(vec![
        ("jsonrpc".to_owned(), Value::String("2.0".to_owned())),
        ("id".to_owned(), Value::Number(Number::from(id))),
        ("method".to_owned(), Value::String(method.to_owned())),
        ("params".to_owned(), Value::Array(params)),
    ])
    .to_string()
}
