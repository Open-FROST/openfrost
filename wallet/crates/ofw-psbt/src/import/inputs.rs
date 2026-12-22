use bitcoin::consensus::serialize;
use bitcoin::psbt::Input;
use bitcoin::{OutPoint, Psbt, TapSighashType, TxOut};
use ofw_wallet::verify_raw_tx;

use crate::{inventory, keys::Keys, Error, Import, Result, Review, WalletCoin, Warning};

impl Review {
    pub(super) fn inputs(
        &mut self,
        p: &Psbt,
        keys: &Keys,
        reader: &Import<'_>,
    ) -> Result<Vec<TxOut>> {
        let known = inventory(reader.coins)?;
        let mut outputs = Vec::with_capacity(p.inputs.len());
        for (vin, (txin, map)) in p.unsigned_tx.input.iter().zip(&p.inputs).enumerate() {
            let coin = known.get(&txin.previous_output);
            let finalized = map.final_script_sig.is_some() || map.final_script_witness.is_some();
            if coin.is_some() && finalized {
                return Err(Error::FinalizedInput(vin));
            }
            let prev = resolve(map, txin.previous_output).ok_or(Error::Prevout(vin))?;
            if let Some(entry) = coin {
                verify(keys, entry, map, &prev, vin)?;
                self.owned_inputs.push(vin);
            } else {
                if claims_wallet(map, keys, reader, &prev) {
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

fn claims_wallet(map: &Input, keys: &Keys, reader: &Import<'_>, prev: &TxOut) -> bool {
    reader.wallet.locate_script(&prev.script_pubkey).is_some()
        || map
            .tap_key_origins
            .values()
            .any(|(_, source)| keys.claims(source))
        || map
            .bip32_derivation
            .values()
            .any(|source| keys.claims(source))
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
    if derived.output != *prev
        || map.tap_internal_key != Some(derived.key)
        || !derived.matches_origins(keys, &map.tap_key_origins, &map.bip32_derivation)
        || script_fields(map)
    {
        return Err(Error::WalletInput(vin));
    }
    Ok(())
}

fn script_fields(map: &Input) -> bool {
    map.tap_merkle_root.is_some()
        || !map.tap_scripts.is_empty()
        || !map.tap_script_sigs.is_empty()
        || !map.partial_sigs.is_empty()
        || map.redeem_script.is_some()
        || map.witness_script.is_some()
        || !map.ripemd160_preimages.is_empty()
        || !map.sha256_preimages.is_empty()
        || !map.hash160_preimages.is_empty()
        || !map.hash256_preimages.is_empty()
}
