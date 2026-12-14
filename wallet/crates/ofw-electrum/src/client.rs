//! This module implements [`ElectrumClient`] with request-ID checks and subscription multiplexing.

use std::fmt;
use std::io::{Read, Write};
use std::time::{Duration, Instant};

use ofw_json::{Limits as JsonLimits, Value};

use crate::deadline_tcp::{deadline_from_duration, remaining_until};
use crate::parse::{parse_server_version, ELECTRUM_MAX_VERSION, ELECTRUM_MIN_VERSION};
use crate::rpc_frame::{encode_request, parse_incoming_frame, IncomingFrame, RawNotification};
use crate::subs::{PendingSubscription, SubscriptionState};
use crate::wire::{LineStream, StreamTimeout};
use crate::{ElectrumError, ElectrumLimits, Notification};

/// Constant privacy-preserving client software label sent during `server.version`.
const CLIENT_NAME: &str = "OpenFROST";

/// `ElectrumClient` speaks Electrum v1.4 JSON-RPC over any bounded stream.
///
/// Interleaved server notifications for active subscriptions queue in arrival order during RPC
/// calls. Any framing error, batch array, ID mismatch, unsolicited notification or mid-line
/// timeout poisons the client closed and discards queued notifications.
pub struct ElectrumClient<S> {
    pub(crate) wire: LineStream<S>,
    pub(crate) limits: ElectrumLimits,
    pub(crate) request_timeout: Duration,
    next_id: u64,
    server_version: (String, String),
    pub(crate) subs: SubscriptionState,
    closed: bool,
}

impl<S> ElectrumClient<S> {
    /// `server_version` returns the negotiated `(server_software, protocol_version)` pair.
    pub fn server_version(&self) -> (&str, &str) {
        (&self.server_version.0, &self.server_version.1)
    }

    /// `supports_unsubscribe` reports whether the server negotiated Electrum v1.4.2.
    pub fn supports_unsubscribe(&self) -> bool {
        self.server_version.1 == ELECTRUM_MAX_VERSION
    }

    /// `is_closed` reports whether the client has been poisoned or closed.
    pub fn is_closed(&self) -> bool {
        self.closed || self.wire.is_closed()
    }

    /// `stream` borrows the underlying transport stream while the client remains open.
    pub fn stream(&self) -> Option<&S> {
        self.wire.get_ref()
    }

    /// `drain_notifications` removes and returns all active queued notifications in order.
    pub fn drain_notifications(&mut self) -> Vec<Notification> {
        if self.is_closed() {
            self.subs.clear_all();
            return Vec::new();
        }
        self.subs.drain_active()
    }

    /// This marks the client closed, drops the stream and clears subscription state.
    pub(crate) fn poison(&mut self) {
        self.closed = true;
        self.wire.close();
        self.subs.clear_all();
    }

    /// This clamps `ofw-json` byte limits to `max_line_bytes`.
    pub(crate) fn json_limits(&self) -> JsonLimits {
        JsonLimits {
            max_bytes: self.limits.json.max_bytes.min(self.limits.max_line_bytes),
            ..self.limits.json
        }
    }
}

impl<S: Read + Write + StreamTimeout> ElectrumClient<S> {
    /// `from_stream` wraps `stream` and negotiates Electrum protocol `["1.4", "1.4.2"]`.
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
            subs: SubscriptionState::default(),
            closed: false,
        };
        let range = Value::Array(vec![
            Value::String(ELECTRUM_MIN_VERSION.to_owned()),
            Value::String(ELECTRUM_MAX_VERSION.to_owned()),
        ]);
        let params = vec![Value::String(CLIENT_NAME.to_owned()), range];
        let result = client.call("server.version", params)?;
        client.server_version = parse_server_version(&result).inspect_err(|_| client.poison())?;
        Ok(client)
    }

    /// This sends one JSON-RPC request and reads its matching reply within `request_timeout`.
    pub(crate) fn call(
        &mut self,
        method: &str,
        params: Vec<Value>,
    ) -> Result<Value, ElectrumError> {
        let deadline = deadline_from_duration(self.request_timeout);
        self.call_until(method, params, deadline, PendingSubscription::None)
    }

    /// This sends one request under `deadline`, arming `pending` only after the request leaves.
    pub(crate) fn call_until(
        &mut self,
        method: &str,
        params: Vec<Value>,
        deadline: Instant,
        pending: PendingSubscription,
    ) -> Result<Value, ElectrumError> {
        if self.is_closed() {
            return Err(ElectrumError::Closed);
        }
        let mut seen_this_call: usize = 0;
        self.drain_pre_request(deadline, &mut seen_this_call)?;
        let id = self.take_next_id()?;
        let encoded = encode_request(id, method, params);
        self.wire
            .write_line_until(encoded.as_bytes(), deadline)
            .inspect_err(|_| self.poison())?;
        self.subs.set_pending_sub(pending);
        let res = self.read_call_response(id, deadline, &mut seen_this_call);
        self.subs.clear_pending_sub();
        res
    }

    /// This inspects frames already buffered in `LineStream` and rejects pre-sent responses.
    fn drain_pre_request(
        &mut self,
        deadline: Instant,
        seen_this_call: &mut usize,
    ) -> Result<(), ElectrumError> {
        while let Some(line) = self.next_pre_request_line(deadline)? {
            match self.parse_checked_frame(&line, deadline, None)? {
                IncomingFrame::Notification(raw) => self.queue_interleaved(raw, seen_this_call)?,
                IncomingFrame::Response(_) => {
                    self.poison();
                    return Err(ElectrumError::IdMismatch);
                }
            }
        }
        Ok(())
    }

    /// This returns a buffered complete line or finishes a partial line in `LineStream`.
    fn next_pre_request_line(
        &mut self,
        deadline: Instant,
    ) -> Result<Option<Vec<u8>>, ElectrumError> {
        if let Some(line) = self.wire.drain_buffered().inspect_err(|_| self.poison())? {
            return Ok(Some(line));
        }
        if self.wire.has_partial_line() {
            return self
                .wire
                .read_line_until(deadline)
                .inspect_err(|_| self.poison())
                .map(Some);
        }
        Ok(None)
    }

    /// This allocates the next monotonic request ID or poisons on overflow.
    fn take_next_id(&mut self) -> Result<u64, ElectrumError> {
        let id = self.next_id;
        let Some(next) = id.checked_add(1) else {
            self.poison();
            return Err(ElectrumError::Closed);
        };
        self.next_id = next;
        Ok(id)
    }

    /// This reads lines until `expected_id` arrives while queueing active notifications.
    fn read_call_response(
        &mut self,
        expected_id: u64,
        deadline: Instant,
        seen_this_call: &mut usize,
    ) -> Result<Value, ElectrumError> {
        loop {
            let line = self
                .wire
                .read_line_until(deadline)
                .inspect_err(|_| self.poison())?;
            match self.parse_checked_frame(&line, deadline, Some(expected_id))? {
                IncomingFrame::Response(payload) => return payload,
                IncomingFrame::Notification(raw) => self.queue_interleaved(raw, seen_this_call)?,
            }
        }
    }

    /// This parses one wire line and fails closed if `deadline` expired during decoding.
    pub(crate) fn parse_checked_frame(
        &mut self,
        line: &[u8],
        deadline: Instant,
        expected_id: Option<u64>,
    ) -> Result<IncomingFrame, ElectrumError> {
        let frame = parse_incoming_frame(line, self.json_limits(), expected_id)
            .inspect_err(|_| self.poison())?;
        self.check_deadline_or_poison(deadline)?;
        Ok(frame)
    }

    /// This poisons the client with `TimedOut` when `deadline` has already elapsed.
    pub(crate) fn check_deadline_or_poison(
        &mut self,
        deadline: Instant,
    ) -> Result<(), ElectrumError> {
        if remaining_until(deadline).is_none() {
            self.poison();
            return Err(ElectrumError::TimedOut);
        }
        Ok(())
    }

    /// This validates and queues one interleaved notification within configured bounds.
    fn queue_interleaved(
        &mut self,
        raw: RawNotification,
        seen_this_call: &mut usize,
    ) -> Result<(), ElectrumError> {
        let outcome = self.subs.accept(raw).inspect_err(|_| self.poison())?;
        *seen_this_call += 1;
        if *seen_this_call > self.limits.max_notifications_per_call {
            self.poison();
            return Err(ElectrumError::TooManyNotifications);
        }
        match outcome {
            crate::subs::AcceptOutcome::Queued(notif) => self
                .subs
                .push_bounded(notif, self.limits.max_queued_notifications)
                .inspect_err(|_| self.poison()),
            crate::subs::AcceptOutcome::IgnoredPremature => Ok(()),
        }
    }
}

impl<S> fmt::Debug for ElectrumClient<S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ElectrumClient")
            .field("server_version", &self.server_version)
            .field("headers_subscribed", &self.subs.headers_subscribed())
            .field("subscribed_count", &self.subs.subscribed_len())
            .field("queued_notifications", &self.subs.queued_len())
            .field("closed", &self.is_closed())
            .finish()
    }
}
