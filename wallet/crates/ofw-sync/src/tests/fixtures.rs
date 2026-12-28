use super::fault::point;
use super::mock::FaultCoreClient;
use crate::{convert, CoreSync};
use bitcoin::consensus::serialize;
use bitcoin::hashes::Hash;
use bitcoin::{
    absolute, transaction, Amount, BlockHash, OutPoint, ScriptBuf, Transaction, TxIn, TxOut, Txid,
};
use ofw_wallet::*;

pub(super) const NET: WalletNetwork = WalletNetwork::Regtest;
const STATIC: &str =
    "tr([deadbeef]79be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798)";

pub(super) fn wallet() -> WalletState {
    let desc = WalletDescriptor::parse(STATIC, NET).unwrap();
    WalletState::new(
        DerivationState::new(desc, 1).unwrap(),
        1,
        Checkpoint::genesis(NET),
    )
    .unwrap()
}

pub(super) fn hash(tag: u8) -> BlockHash {
    BlockHash::from_byte_array([tag; 32])
}
pub(super) fn prev(tag: u8) -> OutPoint {
    OutPoint::new(Txid::from_byte_array([tag; 32]), 0)
}
pub(super) fn own() -> ScriptBuf {
    wallet()
        .derivation()
        .script_at(KeychainKind::External, 0)
        .unwrap()
}

pub(super) fn payment(
    inputs: &[OutPoint],
    amount: u64,
    script: ScriptBuf,
    padding: usize,
) -> VerifiedTx {
    let mut tx = Transaction {
        version: transaction::Version::TWO,
        lock_time: absolute::LockTime::ZERO,
        input: inputs
            .iter()
            .map(|&previous_output| TxIn {
                previous_output,
                ..TxIn::default()
            })
            .collect(),
        output: vec![TxOut {
            value: Amount::from_sat(amount),
            script_pubkey: script,
        }],
    };
    if tx.is_coinbase() {
        tx.input[0].script_sig = ScriptBuf::from_bytes(vec![1, 1]);
    }
    if padding > 0 {
        tx.input[0].witness.push(vec![0; padding]);
    }
    verify_raw_tx(&serialize(&tx), None).unwrap()
}

pub(super) fn received(tag: u8) -> VerifiedTx {
    payment(&[prev(tag)], 100, own(), 0)
}

pub(super) fn client(height: u8) -> FaultCoreClient {
    let mut c = FaultCoreClient::new(height.into(), convert::rpc_hash(hash(height)));
    for h in 1..height {
        c.hashes.insert(h.into(), convert::rpc_hash(hash(h)));
    }
    c.hashes
        .insert(0, convert::rpc_hash(Checkpoint::genesis(NET).hash()));
    c
}

pub(super) struct FaultWalletStore(pub Vec<u8>);
impl WalletStore for FaultWalletStore {
    type Error = ();
    fn load(&mut self) -> Result<Option<Vec<u8>>, ()> {
        Ok(Some(self.0.clone()))
    }
    fn save(&mut self, w: &WalletState) -> Result<(), ()> {
        point("store.save", (), || {
            self.0 = w.to_snapshot_bytes();
            Ok(())
        })
    }
}

pub(super) struct Run {
    pub sync: CoreSync<FaultCoreClient>,
    pub live: WalletState,
    pub store: FaultWalletStore,
}

impl Run {
    pub fn new(live: WalletState, backend: FaultCoreClient) -> Self {
        let store = FaultWalletStore(live.to_snapshot_bytes());
        Self {
            live,
            store,
            sync: CoreSync::new(backend),
        }
    }
    pub fn sync(&mut self) -> Result<SyncReport, crate::SyncError> {
        self.sync
            .sync(&mut self.live, &mut self.store, &Default::default())
    }
    pub fn unchanged(&self, before: &[u8]) {
        assert!(self.live.to_snapshot_bytes() == before);
        assert!(self.store.0 == before);
        roundtrip(&self.live);
    }
}

pub(super) fn roundtrip(w: &WalletState) {
    let bytes = w.to_snapshot_bytes();
    assert!(bytes.len() <= MAX_SNAPSHOT_BYTES);
    let restored = WalletState::from_snapshot_bytes(&bytes, w.network()).unwrap();
    assert!(restored.to_snapshot_bytes() == bytes);
    assert_eq!(restored.txs(), w.txs());
    assert_eq!(restored.utxos(), w.utxos());
    assert_eq!(restored.transactions(), w.transactions());
    assert_eq!(restored.balance(), w.balance());
    assert_eq!(restored.header_chain(), w.header_chain());
    assert_eq!(restored.labels(), w.labels());
}
