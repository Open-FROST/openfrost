use super::*;
use crate::{build, Error};
use bitcoin::bip32::{DerivationPath, Fingerprint};
use bitcoin::hashes::Hash;
use bitcoin::{transaction::Version, Sequence};
use ofw_wallet::{DerivationState, MAX_DERIVED_PER_KEYCHAIN};

#[test]
fn build_matches_the_wallet_and_selector_in_transaction_order() {
    let psbt = proposal();
    let tx = &psbt.unsigned_tx;
    assert_eq!(psbt.version, 0);
    assert_eq!(tx.version, Version::TWO);
    assert_eq!(tx.lock_time, lock());
    let derivation = DerivationState::new(wallet(), 1).unwrap();
    assert_eq!(tx.input.len(), 2);
    for (i, known) in coins().iter().enumerate() {
        let input = &tx.input[i];
        assert_eq!(
            input.previous_output.txid.to_byte_array(),
            known.coin.outpoint.txid
        );
        assert_eq!(input.previous_output.vout, known.coin.outpoint.vout);
        assert_eq!(input.sequence, Sequence::ENABLE_RBF_NO_LOCKTIME);
        assert!(input.script_sig.is_empty() && input.witness.is_empty());
        let map = &psbt.inputs[i];
        assert!(map.non_witness_utxo.is_none());
        let prev = map.witness_utxo.as_ref().unwrap();
        assert_eq!(prev.value.to_sat(), known.coin.value);
        assert_eq!(
            prev.script_pubkey,
            derivation.script_at(known.keychain, known.index).unwrap()
        );
    }
}

#[test]
fn payment_and_internal_change_follow_selector_order() {
    let psbt = proposal();
    let tx = &psbt.unsigned_tx;
    let derivation = DerivationState::new(wallet(), 1).unwrap();
    assert_eq!(tx.output.len(), 2);
    assert_eq!(tx.output[0].script_pubkey, payee());
    assert_eq!(tx.output[0].value.to_sat(), selection().sent);
    assert_eq!(tx.output[1].value.to_sat(), selection().change().unwrap());
    assert_eq!(
        tx.output[1].script_pubkey,
        derivation.script_at(KeychainKind::Internal, 12).unwrap()
    );
}

#[test]
fn origins_include_hardened_prefix_branch_and_leaf_only_for_wallet_keys() {
    let p = proposal();
    let fingerprint: Fingerprint = "73c5da0a".parse().unwrap();
    for (map, tail) in p.inputs.iter().zip(["3/4", "7/8"]) {
        let key = map.tap_internal_key.unwrap();
        let path: DerivationPath = format!("m/86'/0'/0'/9/{tail}").parse().unwrap();
        assert_eq!(map.tap_key_origins.len(), 1);
        assert_eq!(map.tap_key_origins[&key], (vec![], (fingerprint, path)));
    }
    assert_eq!(p.outputs[0], bitcoin::psbt::Output::default());
    let change = &p.outputs[1];
    let path = "m/86'/0'/0'/9/7/12".parse().unwrap();
    assert_eq!(
        change.tap_key_origins[&change.tap_internal_key.unwrap()],
        (vec![], (fingerprint, path))
    );
}

#[test]
fn a_payment_without_change_uses_only_the_selected_coin() {
    let chosen = ofw_select::manual(
        &[coins()[0].coin],
        &[Recipient {
            value: 9800,
            script: ofw_select::Script::Witness(22),
        }],
        FeeRate::from_sat_per_kvb(1000).unwrap(),
    )
    .unwrap();
    assert_eq!(chosen.change(), None);
    let psbt = build(&wallet(), &chosen, &coins(), &[payee()], None, lock()).unwrap();
    assert_eq!(psbt.outputs, [bitcoin::psbt::Output::default()]);
    assert_eq!(psbt.inputs.len(), 1);
    assert!(build(&wallet(), &chosen, &coins(), &[payee()], Some(1), lock()).is_err());
}

#[test]
fn wallet_and_selector_snapshot_disagreement_is_rejected() {
    let make =
        |s: &Selection, c: &[WalletCoin], r: &[ScriptBuf], i| build(&wallet(), s, c, r, i, lock());
    let s = selection();
    assert!(make(&s, &[], &[payee()], Some(1)).is_err());
    assert!(make(&s, &[coins()[0]; 2], &[payee()], Some(1)).is_err());
    assert!(make(&s, &coins(), &[payee()], None).is_err());
    assert!(make(&s, &coins(), &[], Some(1)).is_err());
    assert!(make(&s, &coins(), &[payee(), payee()], Some(1)).is_err());
    assert!(make(&s, &coins(), &[ScriptBuf::from_bytes(vec![1; 22])], Some(1)).is_err());
    assert!(make(&s, &coins(), &[payee()], Some(MAX_DERIVED_PER_KEYCHAIN)).is_err());
    let mut bad = s.clone();
    bad.fee += 1;
    assert_eq!(
        make(&bad, &coins(), &[payee()], Some(1)),
        Err(Error::Selection)
    );
    let mut known = coins();
    known[0].coin.frozen = true;
    assert!(make(&s, &known, &[payee()], Some(1)).is_err());
    known[0].coin.value += 1;
    known[0].coin.frozen = false;
    assert!(make(&s, &known, &[payee()], Some(1)).is_err());
}

#[test]
fn unsupported_descriptor_and_missing_branch_fail() {
    for body in [
        format!("wpkh([12345678/86'/0'/0']{XPUB}/<0;1>/*)"),
        format!("tr([12345678/86'/0'/0']{XPUB}/*)"),
    ] {
        assert!(build(
            &descriptor(&body),
            &selection(),
            &coins(),
            &[payee()],
            Some(0),
            lock()
        )
        .is_err());
    }
}

#[test]
fn confirmation_changes_require_a_fresh_selection() {
    let mut s = selection();
    let mut snapshot = coins();
    snapshot[0].coin.confirmed = false;
    let make =
        |s: &Selection, c: &[WalletCoin]| build(&wallet(), s, c, &[payee()], Some(12), lock());
    assert_eq!(make(&s, &snapshot), Err(Error::Selection));
    s.coins[0].confirmed = false;
    assert!(make(&s, &snapshot).is_ok());
    assert_eq!(make(&s, &coins()), Err(Error::Selection));
}
