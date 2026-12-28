use super::outside::outside;
use super::*;
use crate::Error;
use bitcoin::hashes::Hash;
use bitcoin::{Amount, Psbt, Transaction, TxOut, Witness};
use ofw_wallet::{
    DerivationState,
    KeychainKind::{External, Internal},
    DEFAULT_GAP_LIMIT,
};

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

#[test]
fn duplicate_snapshot_outpoint_fails_on_all_four_review_paths() {
    let mut data = fixture(&wallet(), None);
    let mut p = proposal();
    p.outputs.pop();
    p.unsigned_tx.output.pop();
    p.unsigned_tx.output[0].script_pubkey = payee();
    let duplicate = [coins()[0], coins()[1], coins()[0]];
    let bytes = p.serialize();
    let tx = &p.unsigned_tx;
    let results = [
        data.reader(&duplicate).parse(&bytes).err(),
        data.reader(&duplicate).check_outputs(tx).err(),
        outside(&mut data, &duplicate).parse(&bytes).err(),
        outside(&mut data, &duplicate).check_outputs(tx).err(),
    ];
    assert_eq!(results, [Some(Error::DuplicateCoin); 4]);
    let mut fresh = p.unsigned_tx.clone();
    fresh.output[0].script_pubkey = data.wallet.script_at(External, RECEIVE).unwrap();
    assert_eq!(
        outside(&mut data, &duplicate).check_outputs(&fresh).err(),
        Some(Error::DuplicateCoin)
    );
    assert_eq!(data.wallet.highest_revealed(External), None);
    assert!(data.history.reserved_receives.is_empty());
    data.wallet = DerivationState::new(wallet(), DEFAULT_GAP_LIMIT).unwrap();
    assert_eq!(
        data.reader(&duplicate).parse(&bytes).err(),
        Some(Error::DuplicateCoin)
    );
}

#[test]
fn short_cache_gives_derive_further_before_classifying_frozen_input() {
    let mut data = fixture(&wallet(), None);
    let mut snapshot = coins();
    snapshot[0].coin.frozen = true;
    data.wallet = DerivationState::new(wallet(), DEFAULT_GAP_LIMIT).unwrap();
    data.wallet.mark_used(Internal, snapshot[1].index).unwrap();
    let mut p = proposal();
    p.outputs.pop();
    p.unsigned_tx.output.pop();
    p.unsigned_tx.output[0].script_pubkey = payee();
    assert_eq!(
        data.reader(&snapshot).parse(&p.serialize()).err(),
        Some(Error::DeriveFurther {
            keychain: External,
            through: 24,
        })
    );
}

#[test]
fn different_non_empty_foreign_final_script_sig_gets_no_own_output_exemption() {
    let (data, mut altered, _, snapshot) = observed_mixed_p2sh();
    let mut other_redeem = payee().into_bytes();
    *other_redeem.last_mut().unwrap() ^= 1;
    let other_script = p2sh_p2wpkh_script_sig(Script::from_bytes(&other_redeem));
    assert!(!other_script.is_empty());
    assert_ne!(
        altered.inputs[0].final_script_sig.as_ref(),
        Some(&other_script)
    );
    altered.inputs[0].final_script_sig = Some(other_script);
    assert_eq!(
        data.reader(&snapshot).parse(&altered.serialize()).err(),
        Some(Error::RetiredAddress(0))
    );
}

#[test]
fn synced_payment_recheck_requires_its_own_spent_wallet_inputs() {
    let (data, reviewed, mut snapshot) = super::snapshot::observed();
    let bytes = reviewed.psbt().serialize();
    assert!(data.reader(&snapshot).parse(&bytes).is_ok());
    assert_eq!(
        data.reader(&snapshot[2..]).parse(&bytes).err(),
        Some(Error::UnknownCoin(0))
    );
    let missing_second = [snapshot[0], snapshot[2], snapshot[3]];
    assert_eq!(
        data.reader(&missing_second).parse(&bytes).err(),
        Some(Error::UnknownCoin(1))
    );
    snapshot[0].coin.frozen = true;
    assert_eq!(
        data.reader(&snapshot).parse(&bytes).err(),
        Some(Error::Frozen(0))
    );
}
