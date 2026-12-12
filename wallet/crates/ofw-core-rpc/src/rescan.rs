//! This module computes pruned-node rescan heights and classifies import and prune errors.

use crate::{ChainInfo, CoreRpcError, ImportResult, PrunePolicy};

/// This holds the validated rescan start height before `rescanblockchain` runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PlannedScan {
    pub(crate) start_height: u64,
    pub(crate) clamped_from: Option<u64>,
}

/// This computes the exact rescan height against `chain.prune_height` and `chain.blocks`.
pub(crate) fn compute_scan_start(
    birthday_height: u64,
    policy: PrunePolicy,
    chain: &ChainInfo,
) -> Result<PlannedScan, CoreRpcError> {
    if chain.blocks > i32::MAX as u64 {
        return Err(CoreRpcError::InvalidTarget);
    }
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
) -> Result<PlannedScan, CoreRpcError> {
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

/// This builds a [`PlannedScan`] that was not clamped by pruning.
const fn unclamped_start(start_height: u64) -> PlannedScan {
    PlannedScan {
        start_height,
        clamped_from: None,
    }
}

/// This applies `policy` when `birthday_height` lies below `prune_height`.
fn apply_prune_policy(
    birthday_height: u64,
    prune_height: u64,
    policy: PrunePolicy,
) -> Result<PlannedScan, CoreRpcError> {
    match policy {
        PrunePolicy::StrictBirthday => Err(CoreRpcError::PrunedBelowBirthday {
            birthday_height,
            prune_height,
        }),
        PrunePolicy::ClampToPruned => Ok(PlannedScan {
            start_height: prune_height,
            clamped_from: Some(birthday_height),
        }),
    }
}

/// This checks every descriptor outcome and preserves partial or uncertain post-commit errors.
pub(crate) fn check_import_success(
    results: &[ImportResult],
    start_height: u64,
    min_stop: u64,
) -> Result<(), CoreRpcError> {
    let imported = results.iter().filter(|entry| entry.success).count();
    let Some((failed_index, failed)) = results.iter().enumerate().find(|(_, entry)| !entry.success)
    else {
        return Ok(());
    };
    let (first_cause, _) = classify_failed_import_entry(failed);
    if imported > 0 {
        return Err(CoreRpcError::PartialImport {
            imported,
            failed_index,
            cause: Box::new(first_cause),
        });
    }
    if let Some(cause) = find_uncertain_cause(results) {
        return Err(CoreRpcError::ImportStatusUncertain {
            start_height,
            min_stop,
            cause: Box::new(cause),
        });
    }
    Err(first_cause)
}

/// This scans all failed entries for post-commit rescan aborts or missing error objects.
fn find_uncertain_cause(results: &[ImportResult]) -> Option<CoreRpcError> {
    results
        .iter()
        .filter(|entry| !entry.success)
        .find_map(|entry| {
            let (cause, uncertain) = classify_failed_import_entry(entry);
            uncertain.then_some(cause)
        })
}

/// This extracts the cause of a failed entry and flags post-commit rescan failures or missing errors.
fn classify_failed_import_entry(failed: &ImportResult) -> (CoreRpcError, bool) {
    match &failed.error {
        Some((code, message)) => {
            let uncertain = is_import_rescan_abort(*code, message);
            let cause = CoreRpcError::Rpc {
                code: *code,
                message: message.clone(),
            };
            (cause, uncertain)
        }
        None => (CoreRpcError::InvalidResponse, true),
    }
}

/// This identifies Bitcoin Core `-1` errors raised during `importdescriptors`'s post-commit rescan.
pub(crate) fn is_import_rescan_abort(code: i64, message: &str) -> bool {
    if code != -1 {
        return false;
    }
    let lower = message.to_ascii_lowercase();
    lower.contains("rescan aborted")
        || lower.contains("rescan failed")
        || lower.contains("failed to rescan before time")
}

/// This maps Bitcoin Core RPC errors for pruned or unavailable blocks to [`CoreRpcError::BlockPruned`].
pub(crate) fn map_pruned_error(error: CoreRpcError) -> CoreRpcError {
    match &error {
        CoreRpcError::Rpc { code, message } if is_pruned_or_unavailable(*code, message) => {
            CoreRpcError::BlockPruned
        }
        _ => error,
    }
}

/// This checks whether a Core RPC error reports pruned data or an unavailable explicit block.
fn is_pruned_or_unavailable(code: i64, message: &str) -> bool {
    let lower = message.to_ascii_lowercase();
    (matches!(code, -1 | -4 | -5) && lower.contains("pruned"))
        || (code == -1 && lower.contains("block not available"))
}
