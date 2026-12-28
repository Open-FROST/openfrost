use super::fixtures::*;
use bitcoin::{
    block::{Header, Version},
    consensus::serialize,
    hashes::Hash,
    TxMerkleNode,
};
use ofw_wallet::{Checkpoint, HeaderChain, SyncUpdate, WalletState};

impl super::mock::FaultCoreClient {
    pub fn follow_headers(&mut self, wallet: &WalletState) {
        let chain = wallet.header_chain();
        for height in chain.checkpoint().height()..=chain.tip().0 {
            let hash = chain.hash_at(height).unwrap();
            self.hashes.insert(height, crate::convert::rpc_hash(hash));
        }
    }
}

pub(super) fn with_headers(length: u64) -> WalletState {
    let cp = Checkpoint::genesis(NET);
    let mut headers = HeaderChain::new(cp);
    let mut parent = cp.hash();
    let mut raw = Vec::new();
    for offset in 1..=length as u32 {
        let mut h = Header {
            version: Version::ONE,
            prev_blockhash: parent,
            merkle_root: TxMerkleNode::all_zeros(),
            time: cp.time() + offset,
            bits: cp.bits(),
            nonce: 0,
        };
        while h.validate_pow(h.target()).is_err() {
            h.nonce += 1;
        }
        parent = h.block_hash();
        raw.push(serialize(&h).try_into().unwrap());
    }
    headers.apply_headers(1, &raw).unwrap();
    let mut w = wallet();
    w.apply_sync_update(SyncUpdate::headers(headers, 1, vec![]))
        .unwrap();
    w
}
