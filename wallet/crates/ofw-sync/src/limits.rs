/// Default aggregate wallet conflict references held across transaction replies.
pub const DEFAULT_MAX_CONFLICT_IDS_PER_SYNC: usize = 262_144;
/// Default aggregate transaction bytes returned by gettransaction (32 MiB).
pub const DEFAULT_MAX_TX_BYTES_PER_SYNC: usize = 32 * 1024 * 1024;
/// Default number of typed backend operations across all rounds.
pub const DEFAULT_MAX_RPC_CALLS_PER_SYNC: usize = 65_536;
/// Default retries after Core extends a range during import.
pub const DEFAULT_MAX_WIDENING_RETRIES: usize = 3;
/// Default attempts to observe a stable chain tip.
pub const DEFAULT_MAX_SCAN_ATTEMPTS: usize = 2;

/// Shared limits for one call, including retries.
#[derive(Clone, Copy, Debug)]
pub struct CoreLimits {
    /// Cumulative raw transaction bytes, including cache hits.
    pub max_tx_bytes_per_sync: usize,
    /// Cumulative wallet conflict references.
    pub max_conflict_ids_per_sync: usize,
    /// Typed operations, including failed calls.
    pub max_rpc_calls_per_sync: usize,
    /// Number of widening retries after the initial import.
    pub max_widening_retries: usize,
    /// Number of attempts, including the first scan.
    pub max_scan_attempts: usize,
}

impl Default for CoreLimits {
    fn default() -> Self {
        Self {
            max_tx_bytes_per_sync: DEFAULT_MAX_TX_BYTES_PER_SYNC,
            max_conflict_ids_per_sync: DEFAULT_MAX_CONFLICT_IDS_PER_SYNC,
            max_rpc_calls_per_sync: DEFAULT_MAX_RPC_CALLS_PER_SYNC,
            max_widening_retries: DEFAULT_MAX_WIDENING_RETRIES,
            max_scan_attempts: DEFAULT_MAX_SCAN_ATTEMPTS,
        }
    }
}
