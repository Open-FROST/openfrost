use super::mock::FaultCoreClient;
use crate::convert;
use bitcoin::BlockHash;
use ofw_core_rpc::{CoreUtxo, TxCategory, Txid, WalletTxEntry, WalletTxRaw};
use ofw_wallet::VerifiedTx;

impl FaultCoreClient {
    pub fn add(&mut self, tx: &VerifiedTx, anchor: Option<(u64, BlockHash)>) -> Txid {
        let entry = self.entry(tx, anchor);
        let WalletTxEntry {
            txid,
            block_height,
            block_hash,
            confirmations,
            ..
        } = entry;
        self.entries.push(entry);
        self.raw.insert(
            txid,
            WalletTxRaw {
                txid,
                block_height,
                block_hash,
                confirmations,
                amount_sats: 0,
                fee_sats: None,
                raw_tx: tx.raw_bytes().to_vec(),
                replaced_by_txid: None,
                wallet_conflicts: vec![],
                mempool_conflicts: vec![],
                trusted: None,
                abandoned: None,
            },
        );
        txid
    }

    fn entry(&self, tx: &VerifiedTx, anchor: Option<(u64, BlockHash)>) -> WalletTxEntry {
        let txid = convert::rpc_id(tx.txid());
        let block_height = anchor.map(|a| a.0);
        let block_hash = anchor.map(|a| convert::rpc_hash(a.1));
        let confirmations = block_height.map_or(0, |h| (self.info.blocks - h + 1) as i64);
        WalletTxEntry {
            txid,
            block_height,
            block_hash,
            confirmations,
            amount_sats: 0,
            fee_sats: None,
            address: None,
            vout: None,
            time: 0,
            label: None,
            category: TxCategory::Receive,
            replaced_by_txid: None,
            wallet_conflicts: vec![],
            mempool_conflicts: vec![],
            trusted: None,
            abandoned: None,
        }
    }

    pub fn unspent(&mut self, tx: &VerifiedTx) {
        let txid = convert::rpc_id(tx.txid());
        let out = &tx.transaction().output[0];
        self.unspent.push(CoreUtxo {
            txid,
            vout: 0,
            address: None,
            script_pubkey: out.script_pubkey.to_bytes(),
            amount_sats: out.value.to_sat(),
            confirmations: self.raw[&txid].confirmations as u64,
            spendable: true,
            solvable: true,
            safe: true,
            desc: None,
        });
    }
}
