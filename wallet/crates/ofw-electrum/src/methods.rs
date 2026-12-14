//! This module implements Electrum v1.4 JSON-RPC client methods.

use std::io::{Read, Write};
use std::time::Duration;

use ofw_codec::hex;
use ofw_json::{Number, Value};

use crate::deadline_tcp::deadline_from_duration;
use crate::parse::{
    parse_balance, parse_header_tip, parse_headers_chunk, parse_history, parse_merkle_proof,
    parse_optional_status, parse_utxos, MAX_HEADERS_PER_CALL, MAX_RAW_TX_BYTES,
};
use crate::rpc_frame::{parse_incoming_frame, IncomingFrame};
use crate::subs::{AcceptOutcome, PendingSubscription};
use crate::wire::StreamTimeout;
use crate::{
    parse_electrum_feerate_sat_per_kvb, ElectrumClient, ElectrumError, ElectrumUtxo, HeaderTip,
    HeadersChunk, HistoryItem, MerkleProof, Notification, ScriptBalance, ScriptHash, StatusHash,
    Txid,
};

impl<S: Read + Write + StreamTimeout> ElectrumClient<S> {
    /// `poll_notification` returns the next queued notification or waits up to `wait` for one.
    ///
    /// An idle timeout with zero received bytes returns `Ok(None)` without closing the stream.
    /// A mid-line or post-read deadline expiry poisons the client and returns
    /// [`ElectrumError::TimedOut`].
    pub fn poll_notification(
        &mut self,
        wait: Duration,
    ) -> Result<Option<Notification>, ElectrumError> {
        if self.is_closed() {
            return Err(ElectrumError::Closed);
        }
        if let Some(queued) = self.subs.pop_active() {
            return Ok(Some(queued));
        }
        if let Some(line) = self.wire.drain_buffered().inspect_err(|_| self.poison())? {
            let frame = parse_incoming_frame(&line, self.json_limits(), None)
                .inspect_err(|_| self.poison())?;
            return self.classify_polled_frame(frame);
        }
        let deadline = deadline_from_duration(wait);
        let Some(line) = self
            .wire
            .poll_line_until(deadline)
            .inspect_err(|_| self.poison())?
        else {
            return Ok(None);
        };
        let frame = self.parse_checked_frame(&line, deadline, None)?;
        self.classify_polled_frame(frame)
    }

    /// This accepts a polled notification or poisons on an unsolicited response frame.
    fn classify_polled_frame(
        &mut self,
        frame: IncomingFrame,
    ) -> Result<Option<Notification>, ElectrumError> {
        let IncomingFrame::Notification(raw) = frame else {
            self.poison();
            return Err(ElectrumError::IdMismatch);
        };
        match self.subs.accept(raw).inspect_err(|_| self.poison())? {
            AcceptOutcome::Queued(notif) => Ok(Some(notif)),
            AcceptOutcome::IgnoredPremature => Ok(None),
        }
    }

    /// `ping` sends `server.ping` to verify liveness and keep the session open.
    pub fn ping(&mut self) -> Result<(), ElectrumError> {
        match self.call("server.ping", Vec::new())? {
            Value::Null => Ok(()),
            _ => Err(ElectrumError::Protocol),
        }
    }

    /// `subscribe_headers` subscribes to chain tip updates and returns the server's reported tip.
    ///
    /// A first-time subscription activates only after the initial reply parses cleanly. A
    /// malformed success payload poisons the client so subscription state cannot drift.
    pub fn subscribe_headers(&mut self) -> Result<HeaderTip, ElectrumError> {
        let pending = if self.subs.headers_subscribed() {
            PendingSubscription::None
        } else {
            PendingSubscription::Headers
        };
        let deadline = deadline_from_duration(self.request_timeout);
        let val = self.call_until(
            "blockchain.headers.subscribe",
            Vec::new(),
            deadline,
            pending,
        )?;
        let tip = parse_header_tip(&val).inspect_err(|_| self.poison())?;
        self.subs.set_headers_subscribed(true);
        Ok(tip)
    }

    /// `block_headers` fetches up to 2,016 contiguous 80-byte headers starting at `start_height`.
    ///
    /// The returned [`HeadersChunk`] is untrusted until the caller verifies Proof of Work,
    /// previous-block links and checkpoint linkage before calling [`crate::verify_merkle_root`].
    pub fn block_headers(
        &mut self,
        start_height: u64,
        count: u32,
    ) -> Result<HeadersChunk, ElectrumError> {
        if count > MAX_HEADERS_PER_CALL
            || (count > 0 && start_height.checked_add(u64::from(count - 1)).is_none())
        {
            return Err(ElectrumError::Protocol);
        }
        let params = vec![
            Value::Number(Number::from(start_height)),
            Value::Number(Number::from(u64::from(count))),
        ];
        let val = self.call("blockchain.block.headers", params)?;
        parse_headers_chunk(&val, count)
    }

    /// `subscribe_scripthash` registers `scripthash` for push updates and returns its status.
    ///
    /// A first-time subscription activates only after the initial reply parses cleanly. A
    /// malformed success payload poisons the client so subscription state cannot drift.
    pub fn subscribe_scripthash(
        &mut self,
        scripthash: ScriptHash,
    ) -> Result<Option<StatusHash>, ElectrumError> {
        let pending = if self.subs.contains_scripthash(&scripthash) {
            PendingSubscription::None
        } else {
            PendingSubscription::ScriptHash(scripthash)
        };
        let params = vec![Value::String(scripthash.to_hex())];
        let deadline = deadline_from_duration(self.request_timeout);
        let val = self.call_until("blockchain.scripthash.subscribe", params, deadline, pending)?;
        let status = parse_optional_status(&val).inspect_err(|_| self.poison())?;
        self.subs.insert_scripthash(scripthash);
        Ok(status)
    }

    /// `unsubscribe_scripthash` cancels push updates for `scripthash` and purges queued entries.
    ///
    /// This method requires a negotiated Electrum v1.4.2 session. On a v1.4 session it returns
    /// [`ElectrumError::Protocol`] without sending a request or closing the stream. A malformed
    /// success payload poisons the client so subscription state cannot drift.
    pub fn unsubscribe_scripthash(
        &mut self,
        scripthash: ScriptHash,
    ) -> Result<bool, ElectrumError> {
        if self.is_closed() {
            return Err(ElectrumError::Closed);
        }
        if !self.supports_unsubscribe() {
            return Err(ElectrumError::Protocol);
        }
        let params = vec![Value::String(scripthash.to_hex())];
        let val = self.call("blockchain.scripthash.unsubscribe", params)?;
        let Value::Bool(removed) = val else {
            self.poison();
            return Err(ElectrumError::Protocol);
        };
        self.subs.remove_scripthash(&scripthash);
        self.subs.purge_scripthash(&scripthash);
        Ok(removed)
    }

    /// `get_history` fetches the transaction history list for `scripthash`.
    pub fn get_history(
        &mut self,
        scripthash: ScriptHash,
    ) -> Result<Vec<HistoryItem>, ElectrumError> {
        let params = vec![Value::String(scripthash.to_hex())];
        let val = self.call("blockchain.scripthash.get_history", params)?;
        parse_history(&val, self.limits.max_history_items)
    }

    /// `list_unspent` fetches unspent outputs for `scripthash` and checks cumulative `MAX_MONEY`.
    pub fn list_unspent(
        &mut self,
        scripthash: ScriptHash,
    ) -> Result<Vec<ElectrumUtxo>, ElectrumError> {
        let params = vec![Value::String(scripthash.to_hex())];
        let val = self.call("blockchain.scripthash.listunspent", params)?;
        parse_utxos(&val, self.limits.max_history_items)
    }

    /// `get_balance` fetches confirmed and unconfirmed balances for `scripthash`.
    pub fn get_balance(&mut self, scripthash: ScriptHash) -> Result<ScriptBalance, ElectrumError> {
        let params = vec![Value::String(scripthash.to_hex())];
        let val = self.call("blockchain.scripthash.get_balance", params)?;
        parse_balance(&val)
    }

    /// `get_transaction` fetches raw transaction bytes up to 4 MiB for `txid`.
    ///
    /// This method does not hash the raw transaction. Callers must parse the transaction and check
    /// `tx.compute_txid() == txid` before trusting the bytes.
    pub fn get_transaction(&mut self, txid: Txid) -> Result<Vec<u8>, ElectrumError> {
        let deadline = deadline_from_duration(self.request_timeout);
        let params = vec![Value::String(txid.to_hex())];
        let Value::String(hex_str) = self.call_until(
            "blockchain.transaction.get",
            params,
            deadline,
            PendingSubscription::None,
        )?
        else {
            return Err(ElectrumError::Protocol);
        };
        if hex_str.is_empty() || hex_str.len() > MAX_RAW_TX_BYTES * 2 {
            return Err(ElectrumError::Protocol);
        }
        let raw = hex::decode(&hex_str);
        self.check_deadline_or_poison(deadline)?;
        raw.map_err(|_| ElectrumError::Protocol)
    }

    /// `get_merkle` fetches the Merkle inclusion branch for `txid` at `height`.
    pub fn get_merkle(&mut self, txid: Txid, height: u64) -> Result<MerkleProof, ElectrumError> {
        let params = vec![
            Value::String(txid.to_hex()),
            Value::Number(Number::from(height)),
        ];
        let val = self.call("blockchain.transaction.get_merkle", params)?;
        parse_merkle_proof(&val, height)
    }

    /// `estimate_fee` fetches the server fee estimate in satoshis per kilobyte for `target_blocks`.
    ///
    /// Returns `Ok(None)` when the server answers `-1` because no estimate is available.
    pub fn estimate_fee(&mut self, target_blocks: u32) -> Result<Option<u64>, ElectrumError> {
        if target_blocks == 0 {
            return Err(ElectrumError::Protocol);
        }
        let params = vec![Value::Number(Number::from(u64::from(target_blocks)))];
        let Value::Number(num) = self.call("blockchain.estimatefee", params)? else {
            return Err(ElectrumError::Protocol);
        };
        parse_electrum_feerate_sat_per_kvb(&num)
    }

    /// `broadcast` submits `raw_tx` and validates the server's returned 64-hex transaction ID.
    ///
    /// When `expected_txid` is `Some`, a different returned ID fails with
    /// [`ElectrumError::BroadcastRejected`]. Daemon rejection strings in `"result"` also map to
    /// [`ElectrumError::BroadcastRejected`].
    pub fn broadcast(
        &mut self,
        raw_tx: &[u8],
        expected_txid: Option<Txid>,
    ) -> Result<Txid, ElectrumError> {
        if raw_tx.is_empty() || raw_tx.len() > MAX_RAW_TX_BYTES {
            return Err(ElectrumError::Protocol);
        }
        if self.is_closed() {
            return Err(ElectrumError::Closed);
        }
        let deadline = deadline_from_duration(self.request_timeout);
        let params = vec![Value::String(hex::encode(raw_tx))];
        self.check_deadline_or_poison(deadline)?;
        let res = self.call_until(
            "blockchain.transaction.broadcast",
            params,
            deadline,
            PendingSubscription::None,
        )?;
        let Value::String(hex_txid) = res else {
            return Err(ElectrumError::Protocol);
        };
        let parsed = Txid::from_hex(&hex_txid);
        self.check_deadline_or_poison(deadline)?;
        let txid = parsed.map_err(|_| ElectrumError::BroadcastRejected)?;
        if expected_txid.is_some_and(|expected| txid != expected) {
            return Err(ElectrumError::BroadcastRejected);
        }
        Ok(txid)
    }
}
