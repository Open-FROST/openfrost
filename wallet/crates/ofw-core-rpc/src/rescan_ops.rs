//! This module implements descriptor import and height-based blockchain rescan operations.

use ofw_json::{Number, Value};

use crate::import_codec::{encode_import_now, parse_import_results};
use crate::parse::verify_rescan_reply;
use crate::rescan::{
    check_import_success, compute_scan_start, is_import_rescan_abort, map_pruned_error,
};
use crate::rpc::{encode_wallet_path, RpcLimits};
use crate::transport::Connector;
use crate::{ChainInfo, CoreRpcClient, CoreRpcError, ImportDescriptor, PrunePolicy, ScanStart};

impl<C: Connector> CoreRpcClient<C> {
    /// `import_descriptors_and_rescan` imports watch-only descriptors with `timestamp: "now"` and
    /// rescans by exact block height.
    ///
    /// Bitcoin Core resolves `"now"` to the chain tip median-time-past and applies its two-hour
    /// `TIMESTAMP_WINDOW` during rescan. Sending `"now"` avoids scanning from an older birthday
    /// timestamp. The client then runs `rescanblockchain` from the exact height chosen against the
    /// node's prune height.
    ///
    /// # Errors
    ///
    /// Empty lists, bad descriptor fields, bad wallet names, or heights above `chain.blocks` or
    /// `i32::MAX` return [`CoreRpcError::InvalidTarget`] before any RPC sends. Pruned nodes past
    /// `birthday_height` return [`CoreRpcError::PrunedBelowBirthday`] under
    /// [`PrunePolicy::StrictBirthday`]. Transport, JSON, malformed-reply, and post-commit rescan
    /// abort errors during `importdescriptors` return [`CoreRpcError::ImportStatusUncertain`].
    /// Partial imports return [`CoreRpcError::PartialImport`]. If `rescanblockchain` fails, scans
    /// no blocks, or stops below `chain.blocks`, this returns
    /// [`CoreRpcError::RescanFailedAfterImport`].
    pub fn import_descriptors_and_rescan(
        &mut self,
        wallet: &str,
        descs: &[ImportDescriptor],
        birthday_height: u64,
        policy: PrunePolicy,
        chain: &ChainInfo,
    ) -> Result<ScanStart, CoreRpcError> {
        let wallet_path = encode_wallet_path(wallet)?;
        if descs.is_empty() {
            return Err(CoreRpcError::InvalidTarget);
        }
        let planned = compute_scan_start(birthday_height, policy, chain)?;
        if planned.start_height > i32::MAX as u64 {
            return Err(CoreRpcError::InvalidTarget);
        }
        let encoded: Vec<Value> = descs
            .iter()
            .map(encode_import_now)
            .collect::<Result<_, _>>()?;
        self.dispatch_import(&wallet_path, encoded, planned.start_height, chain.blocks)?;
        let stop_height = self.rescan_to_tip(&wallet_path, planned.start_height, chain.blocks)?;
        Ok(ScanStart {
            start_height: planned.start_height,
            stop_height,
            clamped_from: planned.clamped_from,
        })
    }

    /// `rescan_blockchain` rescans `wallet` from `start_height` and returns the stop height.
    ///
    /// Callers recovering from [`CoreRpcError::RescanFailedAfterImport`] should prefer
    /// [`Self::rescan_blockchain_to_tip`] so the original `min_stop` check stays enforced.
    ///
    /// # Errors
    ///
    /// Invalid wallet names or heights above `i32::MAX` return [`CoreRpcError::InvalidTarget`].
    /// Pruned-data errors map to [`CoreRpcError::BlockPruned`]. A `"stop_height": null` reply
    /// returns [`CoreRpcError::RescanIncomplete`].
    pub fn rescan_blockchain(
        &mut self,
        wallet: &str,
        start_height: u64,
    ) -> Result<u64, CoreRpcError> {
        let wallet_path = encode_wallet_path(wallet)?;
        self.rescan_from_height(&wallet_path, start_height)
    }

    /// `rescan_blockchain_to_tip` rescans `wallet` from `start_height` and requires `stop_height`
    /// to reach at least `min_stop`.
    ///
    /// # Errors
    ///
    /// Invalid wallet names, `start_height > min_stop`, or heights above `i32::MAX` return
    /// [`CoreRpcError::InvalidTarget`]. A `"stop_height": null` reply or a stop height below
    /// `min_stop` returns [`CoreRpcError::RescanIncomplete`].
    pub fn rescan_blockchain_to_tip(
        &mut self,
        wallet: &str,
        start_height: u64,
        min_stop: u64,
    ) -> Result<u64, CoreRpcError> {
        if start_height > min_stop || min_stop > i32::MAX as u64 {
            return Err(CoreRpcError::InvalidTarget);
        }
        let wallet_path = encode_wallet_path(wallet)?;
        let stop = self.rescan_from_height(&wallet_path, start_height)?;
        if stop < min_stop {
            return Err(CoreRpcError::RescanIncomplete {
                start_height,
                stop_height: Some(stop),
            });
        }
        Ok(stop)
    }

    /// This sends `importdescriptors` and marks indeterminate reply failures distinctly.
    fn dispatch_import(
        &mut self,
        wallet_path: &str,
        encoded: Vec<Value>,
        start_height: u64,
        min_stop: u64,
    ) -> Result<(), CoreRpcError> {
        let expected_len = encoded.len();
        let limits = self.limits();
        let params = vec![Value::Array(encoded)];
        let reply = self
            .call(wallet_path, "importdescriptors", params, limits)
            .map_err(|err| classify_import_call_err(err, start_height, min_stop))?;
        let parsed = parse_import_results(&reply, expected_len)
            .map_err(|cause| uncertain_import(start_height, min_stop, cause))?;
        check_import_success(&parsed, start_height, min_stop)
    }

    /// This runs `rescanblockchain` from `start` and enforces `stop_height >= min_stop`.
    fn rescan_to_tip(
        &mut self,
        wallet_path: &str,
        start: u64,
        min_stop: u64,
    ) -> Result<u64, CoreRpcError> {
        let stop = self
            .rescan_from_height(wallet_path, start)
            .map_err(|cause| CoreRpcError::RescanFailedAfterImport {
                start_height: start,
                min_stop,
                cause: Box::new(cause),
            })?;
        if stop < min_stop {
            let cause = CoreRpcError::RescanIncomplete {
                start_height: start,
                stop_height: Some(stop),
            };
            return Err(CoreRpcError::RescanFailedAfterImport {
                start_height: start,
                min_stop,
                cause: Box::new(cause),
            });
        }
        Ok(stop)
    }

    /// This runs `rescanblockchain` from an exact block height and returns the stop height.
    fn rescan_from_height(&mut self, wallet_path: &str, start: u64) -> Result<u64, CoreRpcError> {
        if start > i32::MAX as u64 {
            return Err(CoreRpcError::InvalidTarget);
        }
        let params = vec![Value::Number(Number::from(start))];
        let limits = self.limits().cap(RpcLimits::SMALL);
        let reply = self
            .call(wallet_path, "rescanblockchain", params, limits)
            .map_err(map_pruned_error)?;
        verify_rescan_reply(&reply, start)?.ok_or(CoreRpcError::RescanIncomplete {
            start_height: start,
            stop_height: None,
        })
    }
}

/// This preserves auth or pre-mutation RPC errors and wraps ambiguous import outcomes.
fn classify_import_call_err(error: CoreRpcError, start_height: u64, min_stop: u64) -> CoreRpcError {
    match error {
        CoreRpcError::Rpc { code, ref message } if is_import_rescan_abort(code, message) => {
            uncertain_import(start_height, min_stop, error)
        }
        CoreRpcError::Unauthorized
        | CoreRpcError::InvalidCookie
        | CoreRpcError::InvalidAuth
        | CoreRpcError::Rpc { .. } => error,
        other => uncertain_import(start_height, min_stop, other),
    }
}

/// This builds a [`CoreRpcError::ImportStatusUncertain`] carrying planned scan bounds.
fn uncertain_import(start_height: u64, min_stop: u64, cause: CoreRpcError) -> CoreRpcError {
    CoreRpcError::ImportStatusUncertain {
        start_height,
        min_stop,
        cause: Box::new(cause),
    }
}
