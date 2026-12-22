use super::*;
use crate::{keys::Keys, Error};
use bitcoin::{bip32::Xpub, Psbt};

fn receive() -> Psbt {
    let mut p = proposal();
    let derived = Keys::new(&wallet())
        .unwrap()
        .derive(KeychainKind::External, 5, selection().sent)
        .unwrap();
    p.unsigned_tx.output[0] = derived.output;
    p.outputs[0].tap_key_origins = derived.origins;
    p
}

#[test]
fn a_receive_origin_needs_no_internal_key_field() {
    let p = receive();
    let r = review_receive(&p).unwrap();
    assert_eq!(
        r.review().recipients[0].wallet_location,
        Some((KeychainKind::External, 5))
    );
}

#[test]
fn check_receive_keys_and_scripts_even_without_origin_claims() {
    let mut p = receive();
    p.outputs[0].tap_key_origins.clear();
    let cases: [fn(&mut Psbt); 4] = [
        |p| p.outputs[0].tap_internal_key = p.inputs[0].tap_internal_key,
        |p| p.outputs[0].redeem_script = Some(payee()),
        |p| p.outputs[0].witness_script = Some(payee()),
        |p| {
            p.outputs[0].tap_tree = Some(
                bitcoin::taproot::TaprootBuilder::new()
                    .add_leaf(0, payee())
                    .unwrap()
                    .try_into_taptree()
                    .unwrap(),
            )
        },
    ];
    for edit in cases {
        let mut changed = p.clone();
        edit(&mut changed);
        assert_eq!(review_receive(&changed).err(), Some(Error::Change));
    }
}

#[test]
fn a_foreign_fingerprint_cannot_claim_the_derived_receive_key() {
    let mut p = receive();
    let map = &mut p.outputs[0];
    let (key, (_, source)) = map.tap_key_origins.iter_mut().next().unwrap();
    map.tap_internal_key = Some(*key);
    source.0 = "aabbccdd".parse().unwrap();
    assert_eq!(review_receive(&p).err(), Some(Error::Change));
}

#[test]
fn unrelated_derivations_do_not_change_wallet_ownership() {
    let xpub: Xpub = XPUB.parse().unwrap();
    let source: bitcoin::bip32::KeySource =
        ("aabbccdd".parse().unwrap(), "m/86'/0'/0'".parse().unwrap());
    let extra = (xpub.to_x_only_pub(), (vec![], source.clone()));
    let mut p = proposal();
    p.inputs[0].tap_key_origins.insert(extra.0, extra.1.clone());
    p.inputs[1]
        .bip32_derivation
        .insert(xpub.public_key, source.clone());
    p.outputs[1].tap_key_origins.insert(extra.0, extra.1);
    p.outputs[1]
        .bip32_derivation
        .insert(xpub.public_key, source);
    let r = import::check(&p).unwrap();
    assert_eq!(r.review().owned_inputs, [0, 1]);
    assert_eq!(r.review().change.as_ref().unwrap().index, 12);
    assert_eq!(r.psbt(), &p);
}

#[test]
fn unrelated_keys_cannot_claim_wallet_origins() {
    let mut p = proposal();
    let key = XPUB.parse::<Xpub>().unwrap().public_key;
    let (_, source) = p.inputs[0].tap_key_origins.values().next().unwrap().clone();
    p.inputs[0].bip32_derivation.insert(key, source.clone());
    assert_eq!(import::check(&p).err(), Some(Error::WalletInput(0)));
    p.inputs[0].bip32_derivation.clear();
    p.outputs[1]
        .tap_key_origins
        .insert(key.x_only_public_key().0, (vec![], source));
    assert_eq!(import::check(&p).err(), Some(Error::Change));
}
