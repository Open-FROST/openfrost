use std::collections::BTreeSet;

use bitcoin::secp256k1::{Secp256k1, XOnlyPublicKey};
use bitcoin::{psbt::Output, Psbt, TxOut};
use bitcoin::{taproot::TapTree, ScriptBuf, TapLeafHash};
use ofw_wallet::KeychainKind;

use crate::{
    keys::Keys, Change, ChangeReservation, Error, Import, Payment, Result, Review, Warning,
};

impl Review {
    pub(super) fn outputs(&mut self, p: &Psbt, keys: &Keys, reader: &Import<'_>) -> Result<()> {
        let pin = reader.change.map(|r| change_key(keys, r)).transpose()?;
        for (vout, (out, map)) in p.unsigned_tx.output.iter().zip(&p.outputs).enumerate() {
            if !map.proprietary.is_empty() || !map.unknown.is_empty() {
                self.warnings.push(Warning::OutputExtensions(vout));
            }
            let payment = Payment {
                vout,
                output: out.clone(),
                wallet_location: reader.wallet.locate_script(&out.script_pubkey),
            };
            if let Some(index) = change(keys, out, map, pin)? {
                if self.change.is_some()
                    || payment.wallet_location != Some((KeychainKind::Internal, index))
                {
                    return Err(Error::Change);
                }
                self.change = Some(Change { payment, index });
            } else {
                self.recipients.push(payment);
            }
        }
        if self.change.as_ref().map(|c| c.index) != reader.change.map(ChangeReservation::index) {
            return Err(Error::Change);
        }
        Ok(())
    }
}

type Pin = (XOnlyPublicKey, u32);

fn change_key(keys: &Keys, reservation: &ChangeReservation) -> Result<Pin> {
    let index = reservation.index();
    keys.derive(KeychainKind::Internal, index, 0)
        .map(|d| (d.key, index))
        .map_err(|_| Error::Change)
}

fn location(keys: &Keys, map: &Output, pin: Option<Pin>) -> Result<Option<(KeychainKind, u32)>> {
    if map.tap_key_origins.is_empty() {
        return Ok(pin
            .filter(|(key, _)| map.tap_internal_key == Some(*key))
            .map(|(_, index)| (KeychainKind::Internal, index)));
    }
    map.tap_key_origins
        .values()
        .find(|(_, source)| keys.claims(source))
        .map(|(_, source)| keys.locate(source))
        .transpose()
}

fn change(keys: &Keys, out: &TxOut, map: &Output, pin: Option<Pin>) -> Result<Option<u32>> {
    if map
        .bip32_derivation
        .values()
        .any(|source| keys.claims(source))
    {
        return Err(Error::Change);
    }
    let Some((kind, index)) = location(keys, map, pin)? else {
        return Ok(None);
    };
    if map.redeem_script.is_some()
        || map.witness_script.is_some()
        || !map.bip32_derivation.is_empty()
    {
        return Err(Error::Change);
    }
    if let Some(tree) = &map.tap_tree {
        check_tree_payment(keys, out, map, tree)?;
        return Ok(None);
    }
    let derived = keys
        .derive(kind, index, out.value.to_sat())
        .map_err(|_| Error::Change)?;
    if !derived.matches(out, map.tap_internal_key, &map.tap_key_origins) {
        return Err(Error::Change);
    }
    Ok((kind == KeychainKind::Internal).then_some(index))
}

// A script tree changes the output commitment even with the same internal
// key. Verify wallet claims but keep the entire payment visible.
fn check_tree_payment(keys: &Keys, out: &TxOut, map: &Output, tree: &TapTree) -> Result<()> {
    let key = map.tap_internal_key.ok_or(Error::Change)?;
    let secp = Secp256k1::verification_only();
    if out.script_pubkey != ScriptBuf::new_p2tr(&secp, key, Some(tree.root_hash())) {
        return Err(Error::Change);
    }
    let leaves: BTreeSet<_> = tree
        .script_leaves()
        .map(|leaf| TapLeafHash::from_script(leaf.script(), leaf.version()))
        .collect();
    for (pk, (hashes, source)) in &map.tap_key_origins {
        if !keys.claims(source) {
            continue;
        }
        let (kind, index) = keys.locate(source)?;
        let derived = keys
            .derive(kind, index, out.value.to_sat())
            .map_err(|_| Error::Change)?;
        if *pk != derived.key
            || (*pk != key && hashes.is_empty())
            || hashes.iter().any(|hash| !leaves.contains(hash))
        {
            return Err(Error::Change);
        }
    }
    Ok(())
}
