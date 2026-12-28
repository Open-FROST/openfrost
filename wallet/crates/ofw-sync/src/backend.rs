//! The adapter pays once per typed operation, including the client's compound operations.

use ofw_core_rpc::{
    BlockHash, ChainInfo, ChainNetwork, Connector, CoreRpcClient, CoreRpcError, CoreUtxo,
    ImportDescriptor, ListedDescriptor, PrunePolicy, ScanStart, SinceBlock, Txid, WalletTxRaw,
};

/// Watch-only operations on one trusted Bitcoin Core node.
pub trait CoreBackend {
    /// Read the validated tip and pruning state.
    fn get_blockchain_info(&mut self, network: ChainNetwork) -> Result<ChainInfo, CoreRpcError>;
    /// Read an active chain hash.
    fn get_block_hash(&mut self, height: u64) -> Result<BlockHash, CoreRpcError>;
    /// Load or create a watch-only descriptor wallet and check its type.
    fn ensure_watch_wallet(&mut self, wallet: &str) -> Result<(), CoreRpcError>;
    /// Read installed ranges including Core's automatic extensions.
    fn list_descriptors(&mut self, wallet: &str) -> Result<Vec<ListedDescriptor>, CoreRpcError>;
    /// Import and scan to the tip, clamping to the first available block.
    fn import_descriptors_and_rescan(
        &mut self,
        wallet: &str,
        descriptors: &[ImportDescriptor],
        birthday: u64,
        chain: &ChainInfo,
    ) -> Result<ScanStart, CoreRpcError>;
    /// Resume a height-based rescan through at least the specified tip.
    fn rescan_blockchain_to_tip(
        &mut self,
        wallet: &str,
        start: u64,
        tip: u64,
    ) -> Result<u64, CoreRpcError>;
    /// Read the full wallet history, including spent change.
    fn list_since_block(
        &mut self,
        wallet: &str,
        cursor: Option<BlockHash>,
        target: u32,
        removed: bool,
        change: bool,
    ) -> Result<SinceBlock, CoreRpcError>;
    /// Read outputs in the inclusive confirmation range.
    fn list_unspent(
        &mut self,
        wallet: &str,
        min: u32,
        max: u32,
    ) -> Result<Vec<CoreUtxo>, CoreRpcError>;
    /// Read bytes and the current wallet status for one transaction.
    fn get_wallet_transaction(
        &mut self,
        wallet: &str,
        id: Txid,
    ) -> Result<WalletTxRaw, CoreRpcError>;
}

impl<C: Connector> CoreBackend for CoreRpcClient<C> {
    fn get_blockchain_info(&mut self, network: ChainNetwork) -> Result<ChainInfo, CoreRpcError> {
        self.get_blockchain_info(network)
    }
    fn get_block_hash(&mut self, height: u64) -> Result<BlockHash, CoreRpcError> {
        self.get_block_hash(height)
    }
    fn ensure_watch_wallet(&mut self, wallet: &str) -> Result<(), CoreRpcError> {
        self.ensure_watch_wallet(wallet)
    }
    fn list_descriptors(&mut self, wallet: &str) -> Result<Vec<ListedDescriptor>, CoreRpcError> {
        self.list_descriptors(wallet)
    }
    fn import_descriptors_and_rescan(
        &mut self,
        wallet: &str,
        descriptors: &[ImportDescriptor],
        birthday: u64,
        chain: &ChainInfo,
    ) -> Result<ScanStart, CoreRpcError> {
        self.import_descriptors_and_rescan(
            wallet,
            descriptors,
            birthday,
            PrunePolicy::ClampToPruned,
            chain,
        )
    }
    fn rescan_blockchain_to_tip(
        &mut self,
        wallet: &str,
        start: u64,
        tip: u64,
    ) -> Result<u64, CoreRpcError> {
        self.rescan_blockchain_to_tip(wallet, start, tip)
    }
    fn list_since_block(
        &mut self,
        wallet: &str,
        cursor: Option<BlockHash>,
        target: u32,
        removed: bool,
        change: bool,
    ) -> Result<SinceBlock, CoreRpcError> {
        self.list_since_block(wallet, cursor, target, removed, change)
    }
    fn list_unspent(
        &mut self,
        wallet: &str,
        min: u32,
        max: u32,
    ) -> Result<Vec<CoreUtxo>, CoreRpcError> {
        self.list_unspent(wallet, min, max)
    }
    fn get_wallet_transaction(
        &mut self,
        wallet: &str,
        id: Txid,
    ) -> Result<WalletTxRaw, CoreRpcError> {
        self.get_wallet_transaction(wallet, id)
    }
}
