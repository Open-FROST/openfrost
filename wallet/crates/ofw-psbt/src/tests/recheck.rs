use super::*;
use bitcoin::hashes::Hash;
use bitcoin::{Amount, Psbt, Transaction, TxOut, Witness};
use ofw_wallet::KeychainKind::{External, Internal};

const RECEIVE: u32 = 5;
const CHANGE: u32 = 12;
const SIGNER: u8 = 1;

fn p2sh_p2wpkh_script_sig(redeem: &Script) -> ScriptBuf {
    let mut bytes = Vec::with_capacity(1 + redeem.len());
    bytes.push(redeem.len() as u8);
    bytes.extend_from_slice(redeem.as_bytes());
    ScriptBuf::from_bytes(bytes)
}

fn mixed_p2sh_packet(receive: ScriptBuf) -> Psbt {
    let mut p = finalize::packet(SIGNER);
    let redeem = payee();
    p.inputs[0] = bitcoin::psbt::Input {
        witness_utxo: Some(TxOut {
            value: Amount::from_sat(coins()[0].coin.value),
            script_pubkey: redeem.to_p2sh(),
        }),
        final_script_sig: Some(p2sh_p2wpkh_script_sig(&redeem)),
        final_script_witness: Some(Witness::from_slice(&[vec![1; 72], vec![2; 33]])),
        ..Default::default()
    };
    p.unsigned_tx.output[0].script_pubkey = receive;
    p
}

fn extract_mixed(reviewed: &crate::Reviewed, sig: [u8; 64]) -> Transaction {
    let crate::Extraction::NeedsMempoolTest(pending) = reviewed.finalize(&[sig]).unwrap() else {
        panic!("mixed transaction must need mempool test");
    };
    let done = pending
        .test_mempool_accept(|bytes| {
            let tx: Transaction = bitcoin::consensus::deserialize(bytes).unwrap();
            Some(crate::MempoolResult {
                allowed: true,
                wtxid: tx.compute_wtxid(),
            })
        })
        .unwrap();
    done.transaction().transaction().clone()
}

fn observed_mixed_p2sh() -> (Fixture, Psbt, Transaction, Vec<WalletCoin>) {
    let mut data = fixture(&finalize::signing_wallet(SIGNER), Some(CHANGE));
    let p = mixed_p2sh_packet(data.reserve_receive());
    let mut snapshot = vec![coins()[1]];
    let reviewed = data.reader(&snapshot).parse(&p.serialize()).unwrap();
    let sig = finalize::sign(&reviewed, SIGNER, 1, true);
    let signed_psbt = reviewed.with_signatures(&[sig]).unwrap();
    let extracted = extract_mixed(&reviewed, sig);
    assert_ne!(
        extracted.compute_txid(),
        signed_psbt.unsigned_tx.compute_txid()
    );
    data.history.common_inputs = Some([extracted.input[1].previous_output].into());
    let txid = extracted.compute_txid().to_byte_array();
    for (vout, keychain, index) in [(0, External, RECEIVE), (1, Internal, CHANGE)] {
        data.wallet.mark_used(keychain, index).unwrap();
        snapshot.push(WalletCoin {
            coin: Coin {
                outpoint: OutPoint { txid, vout },
                value: extracted.output[vout as usize].value.to_sat(),
                confirmed: false,
                frozen: false,
            },
            keychain,
            index,
        });
    }
    (data, signed_psbt, extracted, snapshot)
}

#[test]
fn mixed_p2sh_p2wpkh_recheck_accepts_own_outputs_on_psbt_and_raw() {
    let (data, signed_psbt, extracted, snapshot) = observed_mixed_p2sh();
    let reader = data.reader(&snapshot);
    let raw = reader.check_outputs(&extracted).err();
    let psbt = reader.parse(&signed_psbt.serialize()).err();
    assert_eq!([raw, psbt], [None, None]);
}
