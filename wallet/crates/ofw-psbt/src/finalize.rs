use bitcoin::consensus::serialize;
use bitcoin::psbt::Input;
use bitcoin::secp256k1::{Message, Secp256k1, XOnlyPublicKey};
use bitcoin::sighash::{Prevouts, SighashCache};
use bitcoin::{taproot, Psbt};
use bitcoin::{TapSighashType, TxOut, Witness};
use ofw_wallet::{verify_raw_tx, VerifiedTx};

use crate::spending::complete;
use crate::{Error, Result, Reviewed, SIGNATURE_BYTES};

/// A finalized PSBT and the transaction extracted from it.
pub struct Finalized {
    psbt: Psbt,
    transaction: VerifiedTx,
}

impl Finalized {
    /// The PSBT retains the UTXOs, extension maps and final spending data.
    pub fn psbt(&self) -> &Psbt {
        &self.psbt
    }

    /// The network transaction and exact serialized bytes after structural checks.
    pub fn transaction(&self) -> &VerifiedTx {
        &self.transaction
    }
}

impl Reviewed {
    /// Verify one 64-byte BIP-340 signature for each wallet input in
    /// [`crate::Review::owned_inputs`] order. Keep foreign inputs intact.
    /// The caller can pass the resulting PSBT to another signer.
    pub fn with_signatures(&self, signatures: &[[u8; SIGNATURE_BYTES]]) -> Result<Psbt> {
        let owned = &self.review.owned_inputs;
        if owned.is_empty() {
            return Err(Error::NoWalletInputs);
        }
        if owned.len() != signatures.len() {
            return Err(Error::SignatureCount);
        }
        let mut psbt = self.psbt.clone();
        for (&vin, raw) in owned.iter().zip(signatures) {
            let map = psbt.inputs.get_mut(vin).ok_or(Error::WalletInput(vin))?;
            let sig = taproot::Signature::from_slice(raw).map_err(|_| Error::Signature(vin))?;
            if map.tap_key_sig.is_some_and(|prev| prev != sig) {
                return Err(Error::Signature(vin));
            }
            map.tap_key_sig = Some(sig);
        }
        self.verify_signatures(&psbt.inputs)?;
        Ok(psbt)
    }

    pub(crate) fn verify_signatures(&self, inputs: &[Input]) -> Result<()> {
        let secp = Secp256k1::verification_only();
        let prevouts = Prevouts::All(self.prevouts());
        let mut cache = SighashCache::new(&self.psbt.unsigned_tx);
        for &vin in &self.review.owned_inputs {
            let map = inputs.get(vin).ok_or(Error::WalletInput(vin))?;
            let Some(sig) = map.tap_key_sig else {
                continue;
            };
            let key = output_key(self.prevouts().get(vin)).ok_or(Error::WalletInput(vin))?;
            let hash = cache
                .taproot_key_spend_signature_hash(vin, &prevouts, TapSighashType::Default)
                .map_err(|_| Error::Sighash(vin))?;
            secp.verify_schnorr(&sig.signature, &Message::from(hash), &key)
                .map_err(|_| Error::Signature(vin))?;
        }
        Ok(())
    }

    /// Verify the wallet signatures, finalize wallet inputs and extract the
    /// transaction. Foreign inputs must already have final data. Their scripts
    /// are not executed here. Failure leaves this reviewed PSBT unchanged.
    pub fn finalize(&self, signatures: &[[u8; SIGNATURE_BYTES]]) -> Result<Finalized> {
        let mut psbt = self.with_signatures(signatures)?;
        for &vin in &self.review.owned_inputs {
            let map = psbt.inputs.get_mut(vin).ok_or(Error::WalletInput(vin))?;
            finalize_input(map, vin)?;
        }
        for (vin, (map, prev)) in psbt.inputs.iter().zip(self.prevouts()).enumerate() {
            if !complete(map, prev) {
                return Err(Error::IncompleteInput(vin));
            }
        }
        let tx = psbt.clone().extract_tx().map_err(|_| Error::Extraction)?;
        let transaction = verify_raw_tx(&serialize(&tx), None).map_err(|_| Error::Transaction)?;
        Ok(Finalized { psbt, transaction })
    }
}

// The review already compared this P2TR program to the wallet's tweaked
// output. Verify against that exact on-chain key.
fn output_key(prev: Option<&TxOut>) -> Option<XOnlyPublicKey> {
    const VERSION_AND_PUSH: usize = 2;
    let script = &prev?.script_pubkey;
    if !script.is_p2tr() {
        return None;
    }
    XOnlyPublicKey::from_slice(script.as_bytes().get(VERSION_AND_PUSH..)?).ok()
}

fn finalize_input(map: &mut Input, vin: usize) -> Result<()> {
    let sig = map.tap_key_sig.take().ok_or(Error::Signature(vin))?;
    *map = Input {
        final_script_witness: Some(Witness::p2tr_key_spend(&sig)),
        non_witness_utxo: map.non_witness_utxo.take(),
        witness_utxo: map.witness_utxo.take(),
        unknown: std::mem::take(&mut map.unknown),
        proprietary: std::mem::take(&mut map.proprietary),
        ..Input::default()
    };
    Ok(())
}
