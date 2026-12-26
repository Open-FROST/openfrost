use bitcoin::{hashes::Hash, BlockHash};
use ofw_core_rpc as rpc;

#[cfg(test)]
pub(crate) fn rpc_hash(hash: BlockHash) -> rpc::BlockHash {
    rpc::BlockHash::from_internal_bytes(hash.to_byte_array())
}

use ofw_wallet::WalletNetwork;

pub(crate) fn hash(h: rpc::BlockHash) -> BlockHash {
    BlockHash::from_byte_array(*h.as_internal_bytes())
}

pub(crate) fn network(net: WalletNetwork) -> rpc::ChainNetwork {
    match net {
        WalletNetwork::Main => rpc::ChainNetwork::Main,
        WalletNetwork::Testnet3 => rpc::ChainNetwork::Testnet3,
        WalletNetwork::Testnet4 => rpc::ChainNetwork::Testnet4,
        WalletNetwork::Signet => rpc::ChainNetwork::Signet,
        WalletNetwork::Regtest => rpc::ChainNetwork::Regtest,
    }
}

pub(crate) fn rpc_id(id: bitcoin::Txid) -> rpc::Txid {
    rpc::Txid::from_internal_bytes(id.to_byte_array())
}

pub(crate) fn id(id: rpc::Txid) -> bitcoin::Txid {
    bitcoin::Txid::from_byte_array(*id.as_internal_bytes())
}
