use bitcoin::{psbt::Output, Psbt, TxOut};
use ofw_wallet::KeychainKind;

use crate::{keys::Keys, Change, Error, Payment, Result, Review, Warning};

impl Review {
    pub(super) fn outputs(&mut self, p: &Psbt, keys: &Keys, expected: Option<u32>) -> Result<()> {
        for (vout, (out, map)) in p.unsigned_tx.output.iter().zip(&p.outputs).enumerate() {
            if !map.proprietary.is_empty() || !map.unknown.is_empty() {
                self.warnings.push(Warning::OutputExtensions(vout));
            }
            let payment = Payment {
                vout,
                output: out.clone(),
            };
            if let Some(index) = change(keys, out, map)? {
                if self.change.is_some() {
                    return Err(Error::Change);
                }
                self.change = Some(Change { payment, index });
            } else {
                self.recipients.push(payment);
            }
        }
        if let Some(index) = expected {
            if self.change.as_ref().map(|c| c.index) != Some(index) {
                return Err(Error::Change);
            }
        }
        Ok(())
    }
}

// Never hide an output just because the sender marked it as change.
fn change(keys: &Keys, out: &TxOut, map: &Output) -> Result<Option<u32>> {
    let fp = keys.fingerprint();
    if map.bip32_derivation.values().any(|source| source.0 == fp) {
        return Err(Error::Change);
    }
    let Some((_, origin)) = map
        .tap_key_origins
        .values()
        .find(|(_, source)| source.0 == fp)
    else {
        return Ok(None);
    };
    let (kind, index) = keys.locate(origin)?;
    let derived = keys
        .derive(kind, index, out.value.to_sat())
        .map_err(|_| Error::Change)?;
    if !derived.matches(out, map.tap_internal_key, &map.tap_key_origins)
        || map.tap_tree.is_some()
        || map.redeem_script.is_some()
        || map.witness_script.is_some()
        || !map.bip32_derivation.is_empty()
    {
        return Err(Error::Change);
    }
    Ok((kind == KeychainKind::Internal).then_some(index))
}
