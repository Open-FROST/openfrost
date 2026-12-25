use ofw_core_rpc::RpcLimits;
use ofw_wallet::MAX_SNAPSHOT_BYTES;

/// Default retries after Core extends a range during import.
pub const DEFAULT_MAX_WIDENING_RETRIES: usize = 3;
/// Default attempts to observe a stable chain tip.
pub const DEFAULT_MAX_SCAN_ATTEMPTS: usize = 2;

// Allow one full read and another after gap discovery at each of two tips.
const READS_PER_ATTEMPT: usize = 2;
/// Four reads of up to 16 MiB of raw transactions, including cache hits.
pub const DEFAULT_MAX_TX_BYTES_PER_SYNC: usize =
    MAX_SNAPSHOT_BYTES * READS_PER_ATTEMPT * DEFAULT_MAX_SCAN_ATTEMPTS;

// A history reply spends 64 hex digits and two quotes on each conflict ID.
const QUOTED_TXID_BYTES: usize = 66;
const IDS_PER_HISTORY: usize = RpcLimits::HISTORY.http.max_body_bytes / QUOTED_TXID_BYTES;
/// Four reads of a history reply that holds nothing but conflict IDs.
pub const DEFAULT_MAX_CONFLICT_IDS_PER_SYNC: usize =
    IDS_PER_HISTORY * READS_PER_ATTEMPT * DEFAULT_MAX_SCAN_ATTEMPTS;

// A retained header costs 80 bytes. Even the smallest record costs at least
// 60 raw bytes, 32 for its txid, four for length and one for status.
const ITEMS_PER_SNAPSHOT: usize = MAX_SNAPSHOT_BYTES / bitcoin::block::Header::SIZE;
// Each attempt reads chain status twice, checks the checkpoint and old tip,
// ensures the wallet and looks up at most one hash per old header or anchor.
const ATTEMPT_CALLS: usize = 5 + ITEMS_PER_SNAPSHOT;
// Each read lists descriptors, imports or rescans, lists history and unspent
// outputs, then fetches at most one transaction and block hash per record.
const READ_CALLS: usize = 4 + 2 * ITEMS_PER_SNAPSHOT;
/// Includes two extra operations (list and import) per widening retry.
pub const DEFAULT_MAX_RPC_CALLS_PER_SYNC: usize = DEFAULT_MAX_SCAN_ATTEMPTS
    * (ATTEMPT_CALLS + READS_PER_ATTEMPT * READ_CALLS)
    + 2 * DEFAULT_MAX_WIDENING_RETRIES;

/// Shared limits for one call, including retries.
#[derive(Clone, Copy, Debug)]
pub struct CoreLimits {
    /// Cumulative raw transaction bytes, including cache hits.
    pub max_tx_bytes_per_sync: usize,
    /// Cumulative wallet conflict IDs, each counted once per transaction and read.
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
