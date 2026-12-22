use super::*;
use crate::{Error, Import, Reviewed, Warning};
use bitcoin::bip32::{Xpriv, Xpub};
use bitcoin::consensus::deserialize;
use bitcoin::key::TapTweak;
use bitcoin::secp256k1::{Message, Secp256k1, XOnlyPublicKey};
use bitcoin::sighash::{Prevouts, SighashCache};
use bitcoin::{Psbt, TapSighashType, Transaction, Witness};

// These fixed public fixtures have no funds and need no random draws.
fn master(id: u8) -> Xpriv {
    Xpriv::new_master(bitcoin::NetworkKind::Main, &[id; 32]).unwrap()
}

pub(super) fn signing_wallet(id: u8) -> WalletDescriptor {
    let xpub = Xpub::from_priv(&Secp256k1::new(), &master(id));
    descriptor(&format!("tr([{}]{xpub}/<2;6>/*)", xpub.fingerprint()))
}

pub(super) fn packet(id: u8) -> Psbt {
    crate::build(
        &signing_wallet(id),
        &selection(),
        &coins(),
        &[payee()],
        Some(12),
        lock(),
    )
    .unwrap()
}

pub(super) fn read(p: &Psbt, known: &[WalletCoin]) -> Reviewed {
    Import {
        wallet: &signing_wallet(1),
        coins: known,
        lock_time: lock(),
        change_index: None,
    }
    .parse(&p.serialize())
    .unwrap()
}

pub(super) fn sign(r: &Reviewed, id: u8, vin: usize, tweak: bool) -> [u8; 64] {
    sign_with_aux(r, id, vin, tweak, &[0; 32])
}

fn sign_with_aux(r: &Reviewed, id: u8, vin: usize, tweak: bool, aux: &[u8; 32]) -> [u8; 64] {
    let secp = Secp256k1::new();
    let input = &r.psbt().inputs[vin];
    let origin = &input.tap_key_origins.values().next().unwrap().1;
    let key = master(id)
        .derive_priv(&secp, &origin.1)
        .unwrap()
        .to_keypair(&secp);
    let key = if tweak {
        key.tap_tweak(&secp, None).to_keypair()
    } else {
        key
    };
    let digest = SighashCache::new(&r.psbt().unsigned_tx)
        .taproot_key_spend_signature_hash(
            vin,
            &Prevouts::All(r.prevouts()),
            TapSighashType::Default,
        )
        .unwrap();
    secp.sign_schnorr_with_aux_rand(&Message::from(digest), &key, aux)
        .serialize()
}

pub(super) fn verify(tx: &Transaction, r: &Reviewed) {
    let secp = Secp256k1::verification_only();
    let mut cache = SighashCache::new(tx);
    for (vin, input) in tx.input.iter().enumerate() {
        let script = r.prevouts()[vin].script_pubkey.as_bytes();
        let key = XOnlyPublicKey::from_slice(&script[2..]).unwrap();
        let digest = cache
            .taproot_key_spend_signature_hash(
                vin,
                &Prevouts::All(r.prevouts()),
                TapSighashType::Default,
            )
            .unwrap();
        assert_eq!(input.witness.len(), 1);
        let bytes = input.witness.last().unwrap();
        assert_eq!(bytes.len(), 64);
        let sig = bitcoin::taproot::Signature::from_slice(bytes).unwrap();
        secp.verify_schnorr(&sig.signature, &Message::from(digest), &key)
            .unwrap();
    }
}

#[test]
fn signatures_are_verified_then_replaced_by_single_item_witnesses() {
    let p = packet(1);
    let reviewed = read(&p, &coins());
    let signatures = [sign(&reviewed, 1, 0, true), sign(&reviewed, 1, 1, true)];
    let staged = reviewed.with_signatures(&signatures).unwrap();
    for (input, sig) in staged.inputs.iter().zip(signatures) {
        assert_eq!(input.tap_key_sig.unwrap().to_vec(), sig);
        assert!(input.final_script_witness.is_none());
    }
    let final_tx = ready(reviewed.finalize(&signatures).unwrap());
    for input in &final_tx.psbt().inputs {
        assert!(input.tap_key_sig.is_none() && input.sighash_type.is_none());
        assert!(input.tap_internal_key.is_none() && input.tap_key_origins.is_empty());
        assert!(input.witness_utxo.is_some() && input.final_script_witness.is_some());
    }
    let tx: Transaction = deserialize(final_tx.transaction().raw_bytes()).unwrap();
    assert_eq!(tx.compute_txid(), p.unsigned_tx.compute_txid());
    assert_eq!(final_tx.transaction().vsize(), reviewed.review().vbytes);
    assert_eq!(reviewed.psbt(), &p);
    verify(&tx, &reviewed);
}

#[test]
fn bad_count_wrong_key_wrong_order_or_second_signature_leave_the_packet_intact() {
    let p = packet(1);
    let r = read(&p, &coins());
    let first = sign(&r, 1, 0, true);
    let second = sign(&r, 1, 1, true);
    assert_eq!(r.finalize(&[first]).err(), Some(Error::SignatureCount));
    assert_eq!(
        r.finalize(&[first, second, first]).err(),
        Some(Error::SignatureCount)
    );
    for wrong in [second, sign(&r, 2, 0, true), sign(&r, 1, 0, false), [0; 64]] {
        assert_eq!(
            r.finalize(&[wrong, second]).err(),
            Some(Error::Signature(0))
        );
    }
    assert_eq!(r.finalize(&[first, first]).err(), Some(Error::Signature(1)));
    assert_eq!(r.psbt(), &p);
}

#[test]
fn signatures_bind_payments_and_conflicting_signatures_are_never_overwritten() {
    let mut p = packet(1);
    let r = read(&p, &coins());
    let sigs = [sign(&r, 1, 0, true), sign(&r, 1, 1, true)];
    let signed = r.with_signatures(&sigs).unwrap();
    let already = read(&signed, &coins());
    assert!(already
        .review()
        .warnings
        .contains(&Warning::ExistingSignature(0)));
    assert!(already.finalize(&sigs).is_ok());
    let other = sign_with_aux(&r, 1, 0, true, &[1; 32]);
    assert!(r.with_signatures(&[other, sigs[1]]).is_ok());
    assert_eq!(
        already.finalize(&[other, sigs[1]]).err(),
        Some(Error::Signature(0))
    );
    p.unsigned_tx.output[0].value = bitcoin::Amount::from_sat(12_000);
    assert_eq!(
        read(&p, &coins()).finalize(&sigs).err(),
        Some(Error::Signature(0))
    );
}

#[test]
fn mixed_inputs_commit_to_every_prevout_and_require_foreign_completion() {
    let mut p = packet(1);
    p.inputs[0] = packet(2).inputs[0].clone();
    let known = &coins()[1..];
    let r = read(&p, known);
    assert_eq!(r.review().owned_inputs, [1]);
    let local = sign(&r, 1, 1, true);
    assert_eq!(r.finalize(&[local]).err(), Some(Error::IncompleteInput(0)));
    let foreign = sign(&r, 2, 0, true);
    p.inputs[0].final_script_witness = Some(Witness::from_slice(&[foreign]));
    let r = read(&p, known);
    assert!(matches!(
        r.finalize(&[local]),
        Ok(crate::Extraction::NeedsMempoolTest(_))
    ));
    let prev = p.inputs[0].witness_utxo.clone();
    p.inputs[0].witness_utxo.as_mut().unwrap().script_pubkey = payee();
    assert_eq!(
        read(&p, known).finalize(&[local]).err(),
        Some(Error::Signature(1))
    );
    p.inputs[0].witness_utxo = prev;
    p.inputs[0].witness_utxo.as_mut().unwrap().value = bitcoin::Amount::from_sat(9_999);
    assert_eq!(
        read(&p, known).finalize(&[local]).err(),
        Some(Error::Signature(1))
    );
}

#[test]
fn never_sign_on_behalf_of_another_wallet() {
    let foreign = read(&packet(2), &[]);
    assert_eq!(foreign.finalize(&[]).err(), Some(Error::NoWalletInputs));
}

#[test]
fn extraction_keeps_the_bitcoin_fee_guard() {
    let mut p = packet(1);
    let mut known = coins();
    known[0].coin.value = 100_000_000;
    p.inputs[0].witness_utxo.as_mut().unwrap().value =
        bitcoin::Amount::from_sat(known[0].coin.value);
    let r = read(&p, &known);
    let sigs = [sign(&r, 1, 0, true), sign(&r, 1, 1, true)];
    assert_eq!(r.finalize(&sigs).err(), Some(Error::Extraction));
}

#[test]
fn invalid_existing_wallet_signatures_fail_before_a_signing_request() {
    let mut p = packet(1);
    let sig = sign(&read(&p, &coins()), 1, 1, true);
    p.inputs[0].tap_key_sig = Some(bitcoin::taproot::Signature::from_slice(&sig).unwrap());
    let reader = Import {
        wallet: &signing_wallet(1),
        coins: &coins(),
        lock_time: lock(),
        change_index: None,
    };
    assert_eq!(
        reader.parse(&p.serialize()).err(),
        Some(Error::Signature(0))
    );
    p.inputs[1].tap_key_sig = p.inputs[0].tap_key_sig.take();
    assert!(reader.parse(&p.serialize()).is_ok());
    p.unsigned_tx.output[0].value = bitcoin::Amount::from_sat(12_000);
    assert_eq!(
        reader.parse(&p.serialize()).err(),
        Some(Error::Signature(1))
    );
}
