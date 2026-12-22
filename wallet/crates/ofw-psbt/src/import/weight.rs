//! The other signer can replace final data after review. Only use the
//! scriptPubKey committed by our default sighash to choose an estimate.

use bitcoin::transaction::{predict_weight, InputWeightPrediction as Input};
use bitcoin::{Script, Transaction, TxOut, Weight};

use crate::{Error, Result};

// Assume wrapped P2WPKH for P2SH and compressed 2-of-3 multisig for P2WSH.
const P2SH_P2WPKH: Input = Input::from_slice(23, &[72, 33]);
const P2WSH_TWO_OF_THREE: Input = Input::from_slice(0, &[0, 72, 72, 105]);
const ANCHOR: Input = Input::from_slice(0, &[]);
const UNKNOWN: Input = Input::P2PKH_COMPRESSED_MAX;

fn prediction(script: &Script) -> Input {
    if script.is_p2tr() {
        Input::P2TR_KEY_DEFAULT_SIGHASH
    } else if script.is_p2wpkh() {
        Input::P2WPKH_MAX
    } else if script.is_p2sh() {
        P2SH_P2WPKH
    } else if script.is_p2wsh() {
        P2WSH_TWO_OF_THREE
    } else if *script == bitcoin::ScriptBuf::new_p2a() {
        ANCHOR
    } else if script.is_p2pkh() {
        Input::P2PKH_COMPRESSED_MAX
    } else {
        UNKNOWN
    }
}

pub(super) fn estimated_vbytes(tx: &Transaction, prevouts: &[TxOut]) -> Result<u64> {
    let inputs = prevouts.iter().map(|prev| prediction(&prev.script_pubkey));
    let weight = predict_weight(inputs, tx.script_pubkey_lens());
    if weight > Weight::MAX_BLOCK {
        return Err(Error::Transaction);
    }
    Ok(weight.to_vbytes_ceil())
}
