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
            check_metadata(keys, &payment, map, pin)?;
            if let Some((KeychainKind::Internal, index)) = payment.wallet_location {
                self.change = Some(Change { payment, index });
            } else {
                self.recipients.push(payment);
            }
        }
        Ok(())
    }
}

fn change_key(keys: &Keys, reservation: &ChangeReservation) -> Result<XOnlyPublicKey> {
    keys.derive(KeychainKind::Internal, reservation.index(), 0)
        .map(|d| d.key)
        .map_err(|_| Error::Change)
}

fn check_metadata(
    keys: &Keys,
    payment: &Payment,
    map: &Output,
    pin: Option<XOnlyPublicKey>,
) -> Result<()> {
    if let Some((kind, index)) = payment.wallet_location {
        let out = &payment.output;
        let derived = keys
            .derive(kind, index, out.value.to_sat())
            .map_err(|_| Error::Change)?;
        if derived.output != *out
            || map.tap_internal_key.is_some_and(|pk| pk != derived.key)
            || map.tap_tree.is_some()
            || map.redeem_script.is_some()
            || map.witness_script.is_some()
            || !derived.matches_origins(keys, &map.tap_key_origins, &map.bip32_derivation)
        {
            return Err(Error::Change);
        }
        return Ok(());
    }
    check_other_payment(keys, &payment.output, map, pin)
}

fn check_other_payment(
    keys: &Keys,
    out: &TxOut,
    map: &Output,
    pin: Option<XOnlyPublicKey>,
) -> Result<()> {
    if map
        .bip32_derivation
        .values()
        .any(|source| keys.claims(source))
    {
        return Err(Error::Change);
    }
    let claimed = map
        .tap_key_origins
        .values()
        .any(|(_, source)| keys.claims(source));
    let pinned = pin.is_some() && map.tap_internal_key == pin;
    if !claimed && !pinned {
        return Ok(());
    }
    if map.redeem_script.is_some() || map.witness_script.is_some() {
        return Err(Error::Change);
    }
    check_tree_payment(keys, out, map, map.tap_tree.as_ref().ok_or(Error::Change)?)
}

// A script tree changes the output commitment even with the same internal
// key. Verify wallet claims but keep the entire payment visible.
fn check_tree_payment(keys: &Keys, out: &TxOut, map: &Output, tree: &TapTree) -> Result<()> {
    let key = map.tap_internal_key.ok_or(Error::MissingTreeInternalKey)?;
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
