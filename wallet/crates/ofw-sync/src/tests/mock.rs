use super::fault::{point, sweep};
use crate::CoreBackend;
use ofw_core_rpc::*;
use std::collections::{BTreeMap, VecDeque};

#[derive(Clone)]
pub(super) struct FaultCoreClient {
    pub info: ChainInfo,
    pub hashes: BTreeMap<u64, BlockHash>,
    pub descriptors: Vec<ListedDescriptor>,
    pub entries: Vec<WalletTxEntry>,
    pub raw: BTreeMap<Txid, WalletTxRaw>,
    pub unspent: Vec<CoreUtxo>,
    pub tips: VecDeque<ChainInfo>,
    pub calls: Vec<&'static str>,
}

impl FaultCoreClient {
    pub fn new(height: u64, best: BlockHash) -> Self {
        Self {
            info: ChainInfo {
                chain: ChainNetwork::Regtest,
                blocks: height,
                headers: Some(height),
                best_block_hash: best,
                initial_block_download: false,
                pruned: false,
                prune_height: None,
            },
            hashes: BTreeMap::from([(height, best)]),
            descriptors: Vec::new(),
            entries: Vec::new(),
            raw: BTreeMap::new(),
            unspent: Vec::new(),
            tips: VecDeque::new(),
            calls: Vec::new(),
        }
    }

    fn call<T>(
        &mut self,
        label: &'static str,
        f: impl FnOnce(&mut Self) -> Result<T, CoreRpcError>,
    ) -> Result<T, CoreRpcError> {
        point(label, CoreRpcError::Unauthorized, || {
            self.calls.push(label);
            f(self)
        })
    }
}

impl CoreBackend for FaultCoreClient {
    fn get_blockchain_info(&mut self, network: ChainNetwork) -> Result<ChainInfo, CoreRpcError> {
        self.call("rpc.getblockchaininfo", |c| {
            if let Some(info) = c.tips.pop_front() {
                c.info = info;
            }
            assert_eq!(network, c.info.chain);
            Ok(c.info.clone())
        })
    }

    fn get_block_hash(&mut self, height: u64) -> Result<BlockHash, CoreRpcError> {
        self.call("rpc.getblockhash", |c| {
            c.hashes
                .get(&height)
                .copied()
                .ok_or(CoreRpcError::InvalidTarget)
        })
    }

    fn ensure_watch_wallet(&mut self, _: &str) -> Result<(), CoreRpcError> {
        self.call("rpc.ensure_watch_wallet", |_| Ok(()))
    }

    fn list_descriptors(&mut self, _: &str) -> Result<Vec<ListedDescriptor>, CoreRpcError> {
        self.call("rpc.listdescriptors", |c| Ok(c.descriptors.clone()))
    }

    fn import_descriptors_and_rescan(
        &mut self,
        _: &str,
        descs: &[ImportDescriptor],
        birthday: u64,
        chain: &ChainInfo,
    ) -> Result<ScanStart, CoreRpcError> {
        self.call("rpc.import_descriptors_and_rescan", |c| {
            c.descriptors = descs
                .iter()
                .map(|d| ListedDescriptor {
                    desc: d.desc.clone(),
                    active: d.active,
                    internal: d.internal,
                    range: d.range,
                    next_index: d.range.map(|_| 0),
                    timestamp: 0,
                })
                .collect();
            let start = birthday.max(chain.prune_height.unwrap_or_default());
            Ok(ScanStart {
                start_height: start,
                stop_height: chain.blocks,
                clamped_from: (start > birthday).then_some(birthday),
            })
        })
    }

    fn rescan_blockchain_to_tip(&mut self, _: &str, _: u64, tip: u64) -> Result<u64, CoreRpcError> {
        self.call("rpc.rescanblockchain", |_| Ok(tip))
    }

    fn list_since_block(
        &mut self,
        _: &str,
        cursor: Option<BlockHash>,
        target: u32,
        removed: bool,
        change: bool,
    ) -> Result<SinceBlock, CoreRpcError> {
        self.call("rpc.listsinceblock", |c| {
            assert_eq!((cursor, target, removed, change), (None, 1, false, true));
            Ok(SinceBlock {
                transactions: c.entries.clone(),
                removed: vec![],
                last_block: c.info.best_block_hash,
            })
        })
    }

    fn list_unspent(&mut self, _: &str, min: u32, max: u32) -> Result<Vec<CoreUtxo>, CoreRpcError> {
        self.call("rpc.listunspent", |c| {
            assert_eq!((min, max), (0, i32::MAX as u32));
            Ok(c.unspent.clone())
        })
    }

    fn get_wallet_transaction(&mut self, _: &str, id: Txid) -> Result<WalletTxRaw, CoreRpcError> {
        self.call("rpc.gettransaction", |c| {
            c.raw.get(&id).cloned().ok_or(CoreRpcError::InvalidResponse)
        })
    }
}

#[test]
fn rpc_sweep_injects_on_each_side_of_the_call() {
    let mut runs = 0;
    sweep(
        || FaultCoreClient::new(1, BlockHash::from_internal_bytes([1; 32])),
        |c| c.get_block_hash(1).map(|_| ()),
        |c, crash, label| {
            assert_eq!(label, "rpc.getblockhash");
            assert_eq!(c.calls.len(), usize::from(crash));
            runs += 1;
        },
    );
    assert_eq!(runs, 2);
}
