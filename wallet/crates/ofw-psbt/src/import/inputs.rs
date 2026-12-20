use bitcoin::consensus::serialize;
use bitcoin::psbt::Input;
use bitcoin::{OutPoint, Psbt, TapSighashType, TxOut};
use ofw_wallet::verify_raw_tx;

use crate::{keys::Keys, Error, Inventory, Result, Review, WalletCoin, Warning};

impl Review {
    pub(super) fn inputs(
        &mut self,
        p: &Psbt,
        keys: &Keys,
        known: &Inventory,
    ) -> Result<Vec<TxOut>> {
        let mut outputs = Vec::with_capacity(p.inputs.len());
        for (vin, (txin, map)) in p.unsigned_tx.input.iter().zip(&p.inputs).enumerate() {
            let point = txin.previous_output;
            let coin = known.get(&point);
            if coin.is_some()
                && (map.final_script_sig.is_some() || map.final_script_witness.is_some())
            {
                return Err(Error::FinalizedInput(vin));
            }
            let prev = resolve(map, point).ok_or(Error::Prevout(vin))?;
            if let Some(entry) = coin {
                verify(keys, entry, map, &prev, vin)?;
                self.owned_inputs.push(vin);
            } else {
                if claims_wallet(map, keys) {
                    return Err(Error::UnknownCoin(vin));
                }
                self.warnings.push(Warning::ForeignInput(vin));
            }
            self.input_warnings(vin, map);
            outputs.push(prev);
        }
        Ok(outputs)
    }

    fn input_warnings(&mut self, vin: usize, map: &Input) {
        if !map.proprietary.is_empty() || !map.unknown.is_empty() {
            self.warnings.push(Warning::InputExtensions(vin));
        }
        if map.tap_key_sig.is_some() {
            self.warnings.push(Warning::ExistingSignature(vin));
        }
    }
}

fn claims_wallet(map: &Input, keys: &Keys) -> bool {
    let fp = keys.fingerprint();
    map.tap_key_origins
        .values()
        .any(|(_, source)| source.0 == fp)
        || map.bip32_derivation.values().any(|source| source.0 == fp)
}

fn resolve(map: &Input, point: OutPoint) -> Option<TxOut> {
    let Some(tx) = &map.non_witness_utxo else {
        return map.witness_utxo.clone();
    };
    verify_raw_tx(&serialize(tx), Some(point.txid)).ok()?;
    let prev = tx.output.get(usize::try_from(point.vout).ok()?)?;
    if map.witness_utxo.as_ref().is_some_and(|other| other != prev) {
        return None;
    }
    Some(prev.clone())
}

fn verify(keys: &Keys, entry: &WalletCoin, map: &Input, prev: &TxOut, vin: usize) -> Result<()> {
    if entry.coin.frozen {
        return Err(Error::Frozen(vin));
    }
    if map.taproot_hash_ty() != Ok(TapSighashType::Default)
        || map
            .tap_key_sig
            .is_some_and(|sig| sig.sighash_type != TapSighashType::Default)
    {
        return Err(Error::Sighash(vin));
    }
    let derived = keys.derive(entry.keychain, entry.index, entry.coin.value)?;
    if !derived.matches(prev, map.tap_internal_key, &map.tap_key_origins)
        || map.tap_merkle_root.is_some()
        || !map.tap_scripts.is_empty()
        || !map.tap_script_sigs.is_empty()
        || !map.partial_sigs.is_empty()
        || map.redeem_script.is_some()
        || map.witness_script.is_some()
        || !map.bip32_derivation.is_empty()
    {
        return Err(Error::WalletInput(vin));
    }
    Ok(())
}

// Foreign script validity is the other signer's responsibility. Require
// final data for the spending program before using its actual size.
pub(crate) fn complete(input: &Input, prev: &TxOut) -> bool {
    let script = input.final_script_sig.as_ref().filter(|s| !s.is_empty());
    let witness = input
        .final_script_witness
        .as_ref()
        .is_some_and(|w| !w.is_empty());
    if prev.script_pubkey.is_witness_program() {
        return witness && script.is_none();
    }
    if prev.script_pubkey.is_p2sh()
        && script
            .and_then(|s| s.redeem_script())
            .is_some_and(|s| s.is_witness_program())
    {
        return witness;
    }
    script.is_some()
}
