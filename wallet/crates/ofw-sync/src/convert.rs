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
