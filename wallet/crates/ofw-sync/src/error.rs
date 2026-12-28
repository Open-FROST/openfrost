use ofw_core_rpc::CoreRpcError;
use ofw_wallet::WalletError;
use std::fmt;

/// Terminal result of an unsuccessful attempt. RPC replies can contain private text.
pub enum SyncError {
    /// The active chain or an anchor contradicts the checkpoint.
    ReorgBelowCheckpoint,
    /// The new chain cannot replace the current tip.
    InsufficientChainWork,
    /// The node is unavailable, inconsistent or still downloading blocks.
    BackendFailed(CoreRpcError),
    /// An import needs a verified rescan before discovery can finish.
    RescanPending(CoreRpcError),
    /// Core accepted only part of a descriptor import.
    PartialImport(CoreRpcError),
    /// A call, byte or retry budget ran out.
    SyncIncomplete,
    /// Protected history and labels exceed the wallet's snapshot cap.
    SnapshotFull,
    /// The wallet rejected the proposed update.
    Wallet(WalletError),
    /// The store could not atomically replace the snapshot.
    SaveFailed,
}

impl fmt::Debug for SyncError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::ReorgBelowCheckpoint => "ReorgBelowCheckpoint",
            Self::InsufficientChainWork => "InsufficientChainWork",
            Self::BackendFailed(_) => "BackendFailed",
            Self::RescanPending(_) => "RescanPending",
            Self::PartialImport(_) => "PartialImport",
            Self::SyncIncomplete => "SyncIncomplete",
            Self::SnapshotFull => "SnapshotFull",
            Self::SaveFailed => "SaveFailed",
            Self::Wallet(e) => return f.debug_tuple("Wallet").field(e).finish(),
        })
    }
}

impl fmt::Display for SyncError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self, f)
    }
}

impl std::error::Error for SyncError {}

impl From<WalletError> for SyncError {
    fn from(e: WalletError) -> Self {
        match e {
            WalletError::ReorgBelowCheckpoint => Self::ReorgBelowCheckpoint,
            WalletError::InsufficientChainWork => Self::InsufficientChainWork,
            WalletError::SnapshotFull => Self::SnapshotFull,
            other => Self::Wallet(other),
        }
    }
}

impl From<CoreRpcError> for SyncError {
    fn from(e: CoreRpcError) -> Self {
        match e {
            CoreRpcError::PartialImport { .. } => Self::PartialImport(e),
            CoreRpcError::RescanFailedAfterImport { .. }
            | CoreRpcError::ImportStatusUncertain { .. }
            | CoreRpcError::RescanIncomplete { .. } => Self::RescanPending(e),
            _ => Self::BackendFailed(e),
        }
    }
}

pub(crate) fn inconsistent() -> SyncError {
    CoreRpcError::InvalidResponse.into()
}
