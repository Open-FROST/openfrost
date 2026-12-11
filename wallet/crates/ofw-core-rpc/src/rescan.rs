//! This module computes pruned-node rescan heights and classifies import and prune errors.

use crate::{ChainInfo, CoreRpcError, ImportResult, PrunePolicy, ScanStart};

/// This computes the exact rescan height against `chain.prune_height` and `chain.blocks`.
pub(crate) fn compute_scan_start(
    birthday_height: u64,
    policy: PrunePolicy,
    chain: &ChainInfo,
) -> Result<ScanStart, CoreRpcError> {
    let scan = resolve_prune_start(birthday_height, policy, chain)?;
    if scan.start_height > chain.blocks {
        return Err(CoreRpcError::InvalidTarget);
    }
    Ok(scan)
}

/// This checks `chain.prune_height` against `chain.blocks` and applies `policy`.
fn resolve_prune_start(
    birthday_height: u64,
    policy: PrunePolicy,
    chain: &ChainInfo,
) -> Result<ScanStart, CoreRpcError> {
    if !chain.pruned {
        return Ok(unclamped_start(birthday_height));
    }
    let prune_height = chain.prune_height.ok_or(CoreRpcError::InvalidResponse)?;
    if prune_height > chain.blocks {
        return Err(CoreRpcError::InvalidResponse);
    }
    if birthday_height >= prune_height {
        return Ok(unclamped_start(birthday_height));
    }
    apply_prune_policy(birthday_height, prune_height, policy)
}

/// This builds a [`ScanStart`] that was not clamped by pruning.
const fn unclamped_start(start_height: u64) -> ScanStart {
    ScanStart {
        start_height,
        clamped_from: None,
    }
}

/// This applies `policy` when `birthday_height` lies below `prune_height`.
fn apply_prune_policy(
    birthday_height: u64,
    prune_height: u64,
    policy: PrunePolicy,
) -> Result<ScanStart, CoreRpcError> {
    match policy {
        PrunePolicy::StrictBirthday => Err(CoreRpcError::PrunedBelowBirthday {
            birthday_height,
            prune_height,
        }),
        PrunePolicy::ClampToPruned => Ok(ScanStart {
            start_height: prune_height,
            clamped_from: Some(birthday_height),
        }),
    }
}

/// This stops before rescanning when any imported descriptor failed in Bitcoin Core.
pub(crate) fn check_import_success(results: &[ImportResult]) -> Result<(), CoreRpcError> {
    for result in results {
        if !result.success {
            return match &result.error {
                Some((code, message)) => Err(CoreRpcError::Rpc {
                    code: *code,
                    message: message.clone(),
                }),
                None => Err(CoreRpcError::InvalidResponse),
            };
        }
    }
    Ok(())
}

/// This maps Bitcoin Core RPC errors mentioning pruned block data to [`CoreRpcError::BlockPruned`].
pub(crate) fn map_pruned_error(error: CoreRpcError) -> CoreRpcError {
    match &error {
        CoreRpcError::Rpc { code, message }
            if matches!(*code, -1 | -4 | -5) && message.to_ascii_lowercase().contains("pruned") =>
        {
            CoreRpcError::BlockPruned
        }
        _ => error,
    }
}
