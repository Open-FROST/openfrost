use super::*;
use crate::{Error, Warning};
use bitcoin::bip32::ChildNumber;
use bitcoin::psbt::{Output, Psbt};

fn parse(p: &Psbt, index: Option<u32>) -> crate::Result<crate::Reviewed> {
    fixture(&wallet(), index)
        .reader(&coins())
        .parse(&p.serialize())
}

#[test]
fn only_verified_internal_change_can_leave_the_recipient_list() {
    let mut p = proposal();
    p.outputs.swap(0, 1);
    p.unsigned_tx.output.swap(0, 1);
    assert_eq!(
        parse(&p, Some(12))
            .unwrap()
            .review()
            .change
            .as_ref()
            .unwrap()
            .index,
        12
    );
    assert_eq!(parse(&p, Some(10)).err(), Some(Error::Change));
    p.outputs[0] = Output::default();
    assert!(parse(&p, Some(12)).is_ok());
    assert_eq!(parse(&p, None).err(), Some(Error::Change));
}

#[test]
fn wrong_change_script_key_or_origin_and_duplicate_change_fail() {
    let mut p = proposal();
    p.unsigned_tx.output[1].script_pubkey = payee();
    assert_eq!(parse(&p, Some(12)).err(), Some(Error::Change));
    let mut p = proposal();
    p.outputs[1].tap_internal_key = p.inputs[1].tap_internal_key;
    assert_eq!(parse(&p, Some(12)).err(), Some(Error::Change));
    let mut p = proposal();
    let origin = &mut p.outputs[1].tap_key_origins.values_mut().next().unwrap().1;
    origin.1 = origin.1.child(ChildNumber::from_hardened_idx(2).unwrap());
    assert_eq!(parse(&p, Some(12)).err(), Some(Error::Change));
    let mut p = proposal();
    p.outputs[0] = p.outputs[1].clone();
    p.unsigned_tx.output[0].script_pubkey = p.unsigned_tx.output[1].script_pubkey.clone();
    assert_eq!(parse(&p, Some(12)).err(), Some(Error::Change));
}

#[test]
fn a_verified_receive_path_stays_visible_as_payment() {
    let mut p = proposal();
    let receive = crate::keys::Keys::new(&wallet())
        .unwrap()
        .derive(KeychainKind::External, 5, selection().sent)
        .unwrap();
    p.outputs[0].tap_key_origins = receive.origins;
    p.outputs[0].tap_internal_key = Some(receive.key);
    p.unsigned_tx.output[0] = receive.output;
    assert_eq!(review_receive(&p).unwrap().review().recipients[0].vout, 0);
}

#[test]
fn foreign_wallet_stays_reviewable_and_cannot_hide_outputs() {
    let other = descriptor(&format!("tr([aabbccdd/86'/0'/0']{XPUB}/<1;2>/*)"));
    let p = crate::build(&other, &selection(), &coins(), &[payee()], Some(3), lock()).unwrap();
    let r = fixture(&wallet(), None)
        .reader(&[])
        .parse(&p.serialize())
        .unwrap();
    assert_eq!(r.review().recipients.len(), 2);
    assert!(r.review().change.is_none());
    assert!(r.review().owned_inputs.is_empty());
    assert_eq!(r.review().fee, selection().fee);
    assert!(r.review().warnings.contains(&Warning::ForeignInput(0)));
    assert!(r.review().warnings.contains(&Warning::ForeignInput(1)));
    assert!(r.review().warnings.contains(&Warning::EstimatedRate));
}

#[test]
fn a_pinned_child_proves_change_without_origins() {
    let mut p = proposal();
    p.outputs[1].tap_key_origins.clear();
    assert_eq!(parse(&p, None).err(), Some(Error::Change));
    assert_eq!(
        parse(&p, Some(12))
            .unwrap()
            .review()
            .change
            .as_ref()
            .unwrap()
            .index,
        12
    );
    assert_eq!(parse(&p, Some(13)).err(), Some(Error::Change));
    p.unsigned_tx.output[1].script_pubkey = payee();
    assert_eq!(parse(&p, Some(12)).err(), Some(Error::Change));
    let mut p = proposal();
    p.outputs[1].tap_key_origins.clear();
    p.outputs[1].tap_internal_key = p.inputs[0].tap_internal_key;
    assert_eq!(parse(&p, Some(12)).err(), Some(Error::Change));
}

fn alternate_tree(p: &mut Psbt, vout: usize) {
    let tree = bitcoin::taproot::TaprootBuilder::new()
        .add_leaf(0, payee())
        .unwrap()
        .try_into_taptree()
        .unwrap();
    let map = &mut p.outputs[vout];
    p.unsigned_tx.output[vout].script_pubkey = ScriptBuf::new_p2tr(
        &bitcoin::secp256k1::Secp256k1::verification_only(),
        map.tap_internal_key.unwrap(),
        Some(tree.root_hash()),
    );
    map.tap_tree = Some(tree);
}

#[test]
fn alternate_tree_with_the_same_internal_key_is_a_payment() {
    let mut p = proposal();
    alternate_tree(&mut p, 1);
    let review = parse(&p, None).unwrap();
    assert!(review.review().change.is_none());
    assert_eq!(
        review.review().recipients[1].output,
        p.unsigned_tx.output[1]
    );
    assert_eq!(parse(&p, Some(12)).err(), Some(Error::Change));
    p.unsigned_tx.output[1].script_pubkey = proposal().unsigned_tx.output[1].script_pubkey.clone();
    assert_eq!(parse(&p, None).err(), Some(Error::Change));
}

#[test]
fn alternate_tree_payment_can_accompany_real_pinned_change() {
    let mut p = proposal();
    p.outputs[0] = p.outputs[1].clone();
    alternate_tree(&mut p, 0);
    let reviewed = parse(&p, Some(12)).unwrap();
    assert_eq!(reviewed.review().recipients[0].vout, 0);
    assert_eq!(reviewed.review().change.as_ref().unwrap().payment.vout, 1);
    p.outputs[0].tap_key_origins = p.inputs[0].tap_key_origins.clone();
    assert_eq!(parse(&p, Some(12)).err(), Some(Error::Change));
}

#[test]
fn change_only_fees_use_the_amount_returned_to_the_wallet() {
    let mut p = proposal();
    p.outputs.remove(0);
    p.unsigned_tx.output.remove(0);
    for (returned, high) in [(19_999, false), (100, true)] {
        p.unsigned_tx.output[0].value = bitcoin::Amount::from_sat(returned);
        let checked = parse(&p, Some(12)).unwrap();
        assert!(checked.review().recipients.is_empty());
        assert_eq!(checked.review().warnings.contains(&Warning::HighFee), high);
    }
}

#[test]
fn both_tagged_and_unmarked_internal_outputs_require_a_reservation() {
    let mut p = proposal();
    assert_eq!(parse(&p, None).err(), Some(Error::Change));
    p.outputs[1] = Output::default();
    assert_eq!(parse(&p, None).err(), Some(Error::Change));
}

#[test]
fn an_extra_unmarked_internal_payment_cannot_bypass_the_change_limit() {
    let mut p = proposal();
    let state = ofw_wallet::DerivationState::new(wallet(), 20).unwrap();
    p.unsigned_tx.output[0].script_pubkey = state.script_at(KeychainKind::Internal, 15).unwrap();
    assert_eq!(parse(&p, Some(12)).err(), Some(Error::Change));
}

#[test]
fn an_explicit_account_origin_must_reach_the_xpub_depth() {
    for path in ["86'", "86'/0'/0'/3"] {
        let d = descriptor(&format!("tr([73c5da0a/{path}]{XPUB}/9/<3;7>/*)"));
        let built = crate::build(&d, &selection(), &coins(), &[payee()], Some(12), lock());
        assert_eq!(built.err(), Some(Error::Descriptor));
        let data = fixture(&d, Some(12));
        let result = data.reader(&coins()).parse(&proposal().serialize());
        assert_eq!(result.err(), Some(Error::Descriptor));
    }
}

#[test]
fn a_claimed_tree_payment_names_the_missing_internal_key() {
    let mut p = proposal();
    alternate_tree(&mut p, 1);
    p.outputs[1].tap_internal_key = None;
    let error = parse(&p, None).err().unwrap();
    assert_eq!(
        error.to_string(),
        "Tree payment is missing PSBT_OUT_TAP_INTERNAL_KEY"
    );
}
